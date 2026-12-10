use super::*;
use aetherflow_headless::document::Track;

#[derive(Clone)]
pub struct Drag {
    layer: String,
    target: key_selection::TrackTarget,
    track: Track,
    index: usize,
    incoming: bool,
    session: u64,
    revision: u64,
    axis: usize,
}
impl Studio {
    pub(super) fn graph_controls(&mut self, ui: &mut egui::Ui, layer: &Layer) -> bool {
        let target = self.authoring.graph_target.clone();
        let mut tracks: Vec<Track> = match target {
            key_selection::TrackTarget::Layer => {
                aetherflow_headless::modifiers::edit_layer(layer).tracks
            }
            key_selection::TrackTarget::Effect(index) => layer
                .effects
                .get(index)
                .map(|effect| effect.animation.values().cloned().collect())
                .unwrap_or_default(),
        };
        if target == key_selection::TrackTarget::Layer {
            tracks.retain(|track| {
                aetherflow_headless::mask_animation::address(&track.property)
                    .is_none_or(|(_, leaf)| leaf != "path")
            });
        }
        if tracks.is_empty() {
            return false;
        }
        if !tracks
            .iter()
            .any(|t| t.property == self.authoring.graph_property)
        {
            self.authoring.graph_property = tracks[0].property.clone();
        }
        let mut fitted = false;
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("graph_property")
                .selected_text(aetherflow_headless::mask_animation::property_label(
                    layer,
                    &self.authoring.graph_property,
                ))
                .width(95.)
                .show_ui(ui, |ui| {
                    for track in &tracks {
                        let label = aetherflow_headless::mask_animation::property_label(layer, &track.property);
                        if ui.selectable_value(&mut self.authoring.graph_property, track.property.clone(), label).changed() { self.authoring.graph_value_range = None; }
                    }
                });
            let track = tracks
                .iter()
                .find(|t| t.property == self.authoring.graph_property)
                .unwrap();
            if ui.selectable_value(&mut self.authoring.graph_speed, false, "Value").clicked() { self.authoring.graph_value_range = None; }
            if ui.selectable_value(&mut self.authoring.graph_speed, true, "Speed")
                .on_hover_text("Speed is a read-only ordinate in property units per second; key times remain editable.").clicked() { self.authoring.graph_value_range = None; }
            let fit_button=ui.button("Fit Selected Keys").on_hover_text("Fit the active graph track to its selected keys; without a selection, fit all keys.");
            #[cfg(test)]
            {
                self.authoring.graph_fit_button = Some(fit_button.rect);
            }
            if fit_button.clicked() {
                let snap = self.session.snapshot();
                let fps = snap.document.composition().fps.seconds();
                let selected: Vec<_> = track.keys.iter().filter(|key| self.authoring.selected_keys.contains(&key_selection::target_key_id(&layer.id, target.clone(), &track.property, key.time))).collect();
                let keys: Vec<_> = if selected.is_empty() { track.keys.iter().collect() } else { selected };
                if !keys.is_empty() {
                    fitted = true;
                    let mut t0=keys.iter().map(|k|k.time.seconds()*fps).fold(f64::INFINITY,f64::min);
                    let mut t1=keys.iter().map(|k|k.time.seconds()*fps).fold(f64::NEG_INFINITY,f64::max);
                    if (t1-t0).abs()<1e-9 { t0-=1.; t1+=1.; } else {let pad=(t1-t0)*0.12;t0-=pad;t1+=pad;}
                    let frame_count=editor::timeline_frames(&snap.document).unwrap_or(1).max(2) as f64;
                    self.time_view.context=Some((snap.session_id,snap.document.composition().id.clone()));
                    self.time_view.zoom=(frame_count/(t1-t0).max(1.)).clamp(1.,frame_count);
                    self.time_view.start=t0.clamp(0.,(frame_count-frame_count/self.time_view.zoom).max(0.));
                    let mut lo = f64::INFINITY;
                    let mut hi = f64::NEG_INFINITY;
                    if !self.authoring.graph_speed {
                        for key in &keys {
                            if let Some(value) = key.value.as_f64().or_else(|| {
                                key.value.get(self.authoring.graph_axis).and_then(|value| value.as_f64())
                            }) {
                                let scale = graph_speed::display_scale(&track.property, matches!(&target, key_selection::TrackTarget::Effect(_)));
                                lo = lo.min(value * scale);
                                hi = hi.max(value * scale);
                            }
                        }
                    }
                    self.authoring.graph_value_range = (lo.is_finite() && hi.is_finite()).then(|| {
                        let padding = ((hi - lo) * 0.15).max(0.1);
                        [lo - padding, hi + padding]
                    });
                }
            }
            let particle_rate = match &target {
                key_selection::TrackTarget::Effect(index) => layer
                    .effects
                    .get(*index)
                    .is_some_and(|effect| effect.kind == "particles" && track.property == "rate"),
                key_selection::TrackTarget::Layer => false,
            };
            if track.keys[0].value.is_array() {
                if ui.selectable_value(&mut self.authoring.graph_axis, 0, "X").changed() { self.authoring.graph_value_range = None; }
                if ui.selectable_value(&mut self.authoring.graph_axis, 1, "Y").changed() { self.authoring.graph_value_range = None; }
            }
            let interpolation_modes: &[(&str, &str)] = if particle_rate {
                &[("linear", "Linear"), ("hold", "Hold")]
            } else {
                &[
                    ("linear", "Linear"),
                    ("smooth", "Smooth"),
                    ("hold", "Hold"),
                    ("weighted", "Weighted"),
                ]
            };
            for &(mode, label) in interpolation_modes {
                let response = ui.selectable_label(track.interpolation == mode, label);
                let response = if particle_rate {
                    response.on_hover_text(
                        "Animated continuous particle rate supports Linear and Hold interpolation only.",
                    )
                } else {
                    response
                };
                if response.clicked() {
                    if let key_selection::TrackTarget::Effect(index) = target {
                        let mut document = self.session.snapshot().document;
                        let result = (|| -> Result<(), String> {
                            let effect = document
                                .composition_mut()
                                .layers
                                .iter_mut()
                                .find(|item| item.id == layer.id)
                                .and_then(|item| item.effects.get_mut(index))
                                .ok_or_else(|| "Effect no longer exists".to_owned())?;
                            effect
                                .animation
                                .get_mut(&track.property)
                                .ok_or_else(|| "Effect track no longer exists".to_owned())?
                                .interpolation = mode.to_owned();
                            aetherflow_headless::modifiers::finish_edit(&mut document)
                                .map_err(|error| error.to_string())?;
                            document.validate().map_err(|error| error.to_string())?;
                            Ok(())
                        })();
                        match result {
                            Ok(()) => {
                                self.apply(vec![Command::ReplaceDocument { document }]);
                                self.rebind_effect_key_revision();
                            }
                            Err(error) => self.status = error,
                        }
                    } else {
                        match editor::interpolation(
                            &self.session.snapshot().document,
                            &layer.id,
                            &track.property,
                            mode,
                        ) {
                            Ok(command) => self.apply(vec![command]),
                            Err(error) => self.status = error.to_string(),
                        }
                    }
                }
            }
        });
        fitted
    }

    /// One press/release gesture produces one validated history entry.
    pub(super) fn graph_tangents(
        &mut self,
        ui: &mut egui::Ui,
        layer: &Layer,
        track: &Track,
        plot: Rect,
        bounds: [f64; 2],
    ) -> (Track, bool) {
        let snap = self.session.snapshot();
        let (start, span) = self.timeline_view(&snap.document);
        let fps = snap.document.composition().fps.seconds();
        let axis = self.authoring.graph_axis;
        let target = self.authoring.graph_target.clone();
        let value_scale = graph_speed::display_scale(
            &track.property,
            matches!(&target, key_selection::TrackTarget::Effect(_)),
        );
        let component = |v: &serde_json::Value| {
            v.as_f64()
                .or_else(|| v.get(axis).and_then(|v| v.as_f64()))
                .unwrap_or(0.)
                * value_scale
        };
        let screen = |frame: f64, value: f64| {
            egui::pos2(
                plot.left() + plot.width() * ((frame - start) / span) as f32,
                plot.bottom()
                    - plot.height() * ((value - bounds[0]) / (bounds[1] - bounds[0])) as f32,
            )
        };
        let cancelled = ui.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused);
        if cancelled
            || self.authoring.tangent_drag.as_ref().is_some_and(|d| {
                d.session != snap.session_id
                    || d.revision != snap.revision
                    || d.layer != layer.id
                    || d.target != self.authoring.graph_target
                    || d.track.property != track.property
                    || d.axis != axis
            })
        {
            self.authoring.tangent_drag = None;
        }
        let mut candidate = track.clone();
        let mut busy = self.authoring.tangent_drag.is_some() || cancelled;
        if track.interpolation != "weighted" {
            self.authoring.tangent_drag = None;
            return (candidate, busy);
        }
        let pos = ui.input(|i| i.pointer.interact_pos());
        if let Some(d) = self.authoring.tangent_drag.clone() {
            busy = true;
            candidate = d.track.clone();
            if let Some(pos) = pos {
                let neighbor = if d.incoming { d.index - 1 } else { d.index + 1 };
                let key = &d.track.keys[d.index];
                let other = &d.track.keys[neighbor];
                let frame = start + (pos.x - plot.left()) as f64 / plot.width() as f64 * span;
                let value = bounds[0]
                    + (plot.bottom() - pos.y) as f64 / plot.height() as f64
                        * (bounds[1] - bounds[0]);
                let mut tangent = key.tangents.unwrap_or_default();
                let weight = if d.incoming {
                    &mut tangent.incoming
                } else {
                    &mut tangent.outgoing
                };
                weight[0] = ((frame - key.time.seconds() * fps)
                    / ((other.time.seconds() - key.time.seconds()) * fps))
                    .clamp(0., 1.);
                let delta = component(&other.value) - component(&key.value);
                if delta.abs() > 1e-12 {
                    weight[1] = ((value - component(&key.value)) / delta).clamp(0., 1.);
                }
                candidate.keys[d.index].tangents = Some(tangent);
                if ui.input(|i| i.pointer.primary_released()) {
                    self.authoring.tangent_drag = None;
                    if candidate != d.track {
                        match d.target {
                            key_selection::TrackTarget::Layer => self.apply(vec![Command::Track {
                                layer: d.layer,
                                value: candidate.clone(),
                            }]),
                            key_selection::TrackTarget::Effect(index) => {
                                let mut document = self.session.snapshot().document;
                                let result = (|| -> Result<(), String> {
                                    let effect = document
                                        .composition_mut()
                                        .layers
                                        .iter_mut()
                                        .find(|item| item.id == d.layer)
                                        .and_then(|item| item.effects.get_mut(index))
                                        .ok_or_else(|| {
                                            "Effect was removed during tangent edit".to_owned()
                                        })?;
                                    let track = effect
                                        .animation
                                        .get_mut(&candidate.property)
                                        .ok_or_else(|| {
                                            "Effect track was removed during tangent edit"
                                                .to_owned()
                                        })?;
                                    if !track.keys.iter().any(|key| {
                                        key.time.compare(d.track.keys[d.index].time).is_eq()
                                    }) {
                                        return Err(
                                            "Effect key was removed during tangent edit".into()
                                        );
                                    }
                                    *track = candidate.clone();
                                    aetherflow_headless::modifiers::finish_edit(&mut document)
                                        .map_err(|error| error.to_string())?;
                                    document.validate().map_err(|error| error.to_string())
                                })();
                                match result {
                                    Ok(()) => {
                                        self.apply(vec![Command::ReplaceDocument { document }]);
                                        self.rebind_effect_key_revision();
                                    }
                                    Err(error) => self.status = error,
                                }
                            }
                        }
                    }
                }
                ui.ctx().request_repaint();
            }
        }
        for (index, key) in candidate.keys.iter().enumerate() {
            let selected = match self.authoring.graph_target {
                key_selection::TrackTarget::Layer => {
                    self.selected_key(&layer.id, &track.property, key.time)
                }
                key_selection::TrackTarget::Effect(index) => {
                    self.selected_effect_key(&layer.id, index, &track.property, key.time)
                }
            };
            if !selected {
                continue;
            }
            for incoming in [true, false] {
                let neighbor = if incoming {
                    index.checked_sub(1)
                } else {
                    (index + 1 < track.keys.len()).then_some(index + 1)
                };
                let Some(neighbor) = neighbor else {
                    continue;
                };
                let other = &track.keys[neighbor];
                let tangent = key.tangents.unwrap_or_default();
                let weights = if incoming {
                    tangent.incoming
                } else {
                    tangent.outgoing
                };
                let frame = key.time.seconds() * fps;
                let value = component(&key.value);
                let end = screen(
                    frame + (other.time.seconds() * fps - frame) * weights[0],
                    value + (component(&other.value) - value) * weights[1],
                );
                let hit = Rect::from_center_size(end, Vec2::splat(14.));
                let response = ui.interact(
                    hit,
                    ui.id().with(("temporal_handle", index, incoming)),
                    egui::Sense::hover(),
                );
                response.on_hover_text("Drag weighted tangent · horizontal: time influence · vertical: value influence · Esc cancels").on_hover_cursor(egui::CursorIcon::Grab);
                if !cancelled
                    && ui.input(|i| i.pointer.primary_pressed())
                    && pos.is_some_and(|p| {
                        hit.contains(p)
                            && ui.clip_rect().contains(p)
                            && ui.ctx().layer_id_at(p) == Some(ui.layer_id())
                    })
                {
                    self.authoring.tangent_drag = Some(Drag {
                        layer: layer.id.clone(),
                        target: self.authoring.graph_target.clone(),
                        track: track.clone(),
                        index,
                        incoming,
                        session: snap.session_id,
                        revision: snap.revision,
                        axis,
                    });
                    self.authoring.graph_scrub = false;
                    self.authoring.graph_drag = None;
                    self.playing = false;
                    busy = true;
                }
                ui.painter().with_clip_rect(plot).line_segment(
                    [screen(frame, value), end],
                    egui::Stroke::new(1., Color32::from_rgb(120, 180, 220)),
                );
                ui.painter().with_clip_rect(plot).circle_stroke(
                    end,
                    4.,
                    egui::Stroke::new(1.5, Color32::from_rgb(120, 180, 220)),
                );
            }
        }
        (candidate, busy)
    }
}

#[cfg(test)]
mod effect_graph_tests {
    use super::*;

    fn document(weighted: bool) -> Document {
        let mut doc = editor::blank();
        let mut effect = aetherflow_headless::effects::default_effect("glow");
        effect.animation.insert(
            "amount".into(),
            Track {
                property: "amount".into(),
                interpolation: if weighted { "weighted" } else { "linear" }.into(),
                keys: vec![
                    aetherflow_headless::document::Key {
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!(1.0),
                        tangents: weighted.then(Default::default),
                    },
                    aetherflow_headless::document::Key {
                        time: Time::new(2, 1).unwrap(),
                        value: serde_json::json!(3.0),
                        tangents: weighted.then(Default::default),
                    },
                ],
            },
        );
        doc.composition_mut().layers[0].effects.push(effect);
        editor::feature(&mut doc, "color-effects.v1");
        editor::feature(&mut doc, "image-effects.v1");
        if weighted {
            editor::feature(&mut doc, "eased-tracks.v1");
            editor::feature(&mut doc, "weighted-tangents.v1");
        }
        doc
    }

    fn studio(weighted: bool) -> Studio {
        let (tx, _) = std::sync::mpsc::sync_channel(1);
        let (_, rx) = std::sync::mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        studio.session = Session::new(document(weighted)).unwrap();
        studio.selected = studio.session.snapshot().document.composition().layers[0]
            .id
            .clone();
        studio.authoring.graph_target = key_selection::TrackTarget::Effect(0);
        studio.authoring.graph_property = "amount".into();
        studio
            .authoring
            .selected_keys
            .insert(key_selection::effect_key_id(
                &studio.selected,
                0,
                "amount",
                Time::new(0, 1).unwrap(),
            ));
        let snapshot = studio.session.snapshot();
        studio.authoring.effect_key_revision = Some((snapshot.session_id, snapshot.revision));
        studio
    }

    fn click(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        }
    }

    #[test]
    fn effect_graph_interpolation_and_tangent_commits_keep_target_and_layer_tracks_clean() {
        let ctx = egui::Context::default();
        let mut linear_studio = studio(false);
        let original_layer_tracks = linear_studio.layer().unwrap().tracks;
        let mut smooth = None;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600., 300.),
                )),
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let layer = linear_studio.layer().unwrap();
                    linear_studio.graph_controls(ui, &layer);
                });
            },
        );
        for shape in &output.shapes {
            if let egui::Shape::Text(text) = &shape.shape {
                if text.galley.text() == "Smooth" {
                    smooth = Some(text.pos + text.galley.size() * 0.5);
                }
            }
        }
        output.textures_delta.clear();
        let smooth = smooth.expect("graph interpolation control");
        for pressed in [true, false] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(600., 300.),
                    )),
                    events: vec![egui::Event::PointerMoved(smooth), click(smooth, pressed)],
                    ..Default::default()
                },
                |root| {
                    egui::CentralPanel::default().show(root, |ui| {
                        let layer = linear_studio.layer().unwrap();
                        linear_studio.graph_controls(ui, &layer);
                    });
                },
            );
            output.textures_delta.clear();
        }
        assert_eq!(
            linear_studio.layer().unwrap().effects[0].animation["amount"].interpolation,
            "smooth"
        );
        assert_eq!(linear_studio.layer().unwrap().tracks, original_layer_tracks);
        assert_eq!(
            linear_studio.authoring.graph_target,
            key_selection::TrackTarget::Effect(0)
        );
        assert_eq!(linear_studio.authoring.selected_keys.len(), 1);
        assert_eq!(
            linear_studio.authoring.effect_key_revision,
            Some((
                linear_studio.session.snapshot().session_id,
                linear_studio.session.revision()
            ))
        );

        let mut studio = studio(true);
        let original_layer_tracks = studio.layer().unwrap().tracks;
        let plot = Rect::from_min_max(egui::pos2(20., 20.), egui::pos2(420., 220.));
        let tangent_frame = |studio: &mut Studio, events: Vec<egui::Event>| {
            let mut centers = Vec::new();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(500., 300.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let layer = studio.layer().unwrap();
                    let track = layer.effects[0].animation["amount"].clone();
                    studio.graph_tangents(ui, &layer, &track, plot, [0., 4.]);
                },
            );
            for shape in &output.shapes {
                if let egui::Shape::Circle(circle) = &shape.shape {
                    if (circle.radius - 4.).abs() < f32::EPSILON {
                        centers.push(circle.center);
                    }
                }
            }
            output.textures_delta.clear();
            centers
        };
        let handles = tangent_frame(&mut studio, vec![]);
        assert_eq!(
            handles.len(),
            1,
            "one selected effect key has one tangent handle"
        );
        let start = handles[0];
        let destination = start + egui::vec2(0., 12.);
        tangent_frame(
            &mut studio,
            vec![egui::Event::PointerMoved(start), click(start, true)],
        );
        tangent_frame(&mut studio, vec![egui::Event::PointerMoved(destination)]);
        tangent_frame(
            &mut studio,
            vec![
                egui::Event::PointerMoved(destination),
                click(destination, false),
            ],
        );
        assert_ne!(
            studio.layer().unwrap().effects[0].animation["amount"].keys[0].tangents,
            Some(Default::default())
        );
        assert_eq!(studio.layer().unwrap().tracks, original_layer_tracks);
        assert_eq!(
            studio.authoring.graph_target,
            key_selection::TrackTarget::Effect(0)
        );
        assert_eq!(studio.authoring.selected_keys.len(), 1);
        assert_eq!(
            studio.authoring.effect_key_revision,
            Some((
                studio.session.snapshot().session_id,
                studio.session.revision()
            ))
        );
    }

    #[test]
    fn particle_rate_graph_offers_only_linear_and_hold() {
        let mut doc = editor::blank();
        let mut effect = aetherflow_headless::effects::default_effect("particles");
        effect.params.insert("particle_system_version".into(), 2.0);
        effect.animation.insert(
            "rate".into(),
            Track {
                property: "rate".into(),
                interpolation: "linear".into(),
                keys: vec![
                    aetherflow_headless::document::Key {
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!(2.0),
                        tangents: None,
                    },
                    aetherflow_headless::document::Key {
                        time: Time::new(2, 1).unwrap(),
                        value: serde_json::json!(4.0),
                        tangents: None,
                    },
                ],
            },
        );
        doc.composition_mut().layers[0].effects.push(effect);
        editor::feature(&mut doc, "color-effects.v1");
        editor::feature(&mut doc, "image-effects.v1");
        let mut studio = studio(false);
        studio.session = Session::new(doc).unwrap();
        studio.selected = studio.session.snapshot().document.composition().layers[0]
            .id
            .clone();
        studio.authoring.graph_target = key_selection::TrackTarget::Effect(0);
        studio.authoring.graph_property = "rate".into();
        let layer = studio.layer().unwrap().clone();
        let context = egui::Context::default();
        let mut output = context.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(600., 300.),
                )),
                ..Default::default()
            },
            |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    studio.graph_controls(ui, &layer);
                });
            },
        );
        let labels = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>();
        output.textures_delta.clear();
        assert!(labels.iter().any(|label| label == "Linear"));
        assert!(labels.iter().any(|label| label == "Hold"));
        assert!(!labels.iter().any(|label| label == "Smooth"));
        assert!(!labels.iter().any(|label| label == "Weighted"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tangent_drag_previews_then_commits_once_and_undo_restores() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.sync_fields();
        let layer = s.layer().unwrap();
        let property = layer.tracks[0].property.clone();
        let command = editor::interpolation(
            &s.session.snapshot().document,
            &layer.id,
            &property,
            "weighted",
        )
        .unwrap();
        s.apply(vec![command]);
        let layer = s.layer().unwrap();
        let track = layer
            .tracks
            .iter()
            .find(|t| t.property == property)
            .unwrap()
            .clone();
        s.select_property_keys(&layer.id, &property, false);
        let axis = 0;
        let component = |v: &serde_json::Value| {
            v.as_f64()
                .or_else(|| v.get(axis).and_then(|v| v.as_f64()))
                .unwrap()
        };
        let values: Vec<_> = track.keys.iter().map(|k| component(&k.value)).collect();
        let low = values.iter().copied().fold(f64::INFINITY, f64::min) - 1.;
        let high = values.iter().copied().fold(f64::NEG_INFINITY, f64::max) + 1.;
        let (start, span) = s.timeline_view(&s.session.snapshot().document);
        let fps = s.session.snapshot().document.composition().fps.seconds();
        let plot = Rect::from_min_max(egui::pos2(20., 20.), egui::pos2(820., 320.));
        let frame = (track.keys[0].time.seconds()
            + (track.keys[1].time.seconds() - track.keys[0].time.seconds()) / 3.)
            * fps;
        let p = egui::pos2(
            plot.left() + plot.width() * ((frame - start) / span) as f32,
            plot.bottom() - plot.height() * ((values[0] - low) / (high - low)) as f32,
        );
        let q = p + egui::vec2(25., -20.);
        let ctx = egui::Context::default();
        let run = |s: &mut Studio, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900., 400.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    s.graph_tangents(ui, &layer, &track, plot, [low, high]);
                },
            );
            out.textures_delta.clear();
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        run(&mut s, vec![]);
        run(&mut s, vec![]);
        let revision = s.session.revision();
        run(&mut s, vec![egui::Event::PointerMoved(p), button(p, true)]);
        run(&mut s, vec![egui::Event::PointerMoved(q)]);
        assert_eq!(s.session.revision(), revision);
        assert!(s.authoring.tangent_drag.is_some());
        run(&mut s, vec![button(q, false)]);
        assert_eq!(s.session.revision(), revision + 1);
        assert!(s.authoring.tangent_drag.is_none());
        assert_ne!(s.layer().unwrap().tracks, layer.tracks);
        s.history(false);
        assert_eq!(s.layer().unwrap().tracks, layer.tracks);
    }
}
