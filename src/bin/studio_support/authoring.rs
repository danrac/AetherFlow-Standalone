use super::*;
use aetherflow_headless::document::Track;
use std::collections::{BTreeMap, BTreeSet};

pub use aetherflow_headless::text::TextSource as TextDraft;
#[derive(Clone)]
pub struct EffectModuleSnapshot {
    pub history_index: usize,
    pub effects: Vec<aetherflow_headless::document::Effect>,
    pub closed: BTreeSet<usize>,
    pub selected: BTreeSet<usize>,
}
#[derive(Default)]
pub struct State {
    pub guides: rulers::State,
    pub views: four_views::State,
    pub comp_gizmo: comp_gizmo::State,
    pub effect_clipboard: Option<Vec<aetherflow_headless::document::Effect>>,
    pub inline_effect_focus: bool,
    pub effect_drag_ui: Option<egui::Id>,
    pub effect_drag: Option<(u64, usize)>,
    pub effect_closed: BTreeMap<String, BTreeSet<usize>>,
    pub effect_closed_ids: BTreeMap<String, BTreeSet<String>>,
    pub effect_order: BTreeMap<String, Vec<aetherflow_headless::document::Effect>>,
    pub effect_module_history: BTreeMap<String, Vec<EffectModuleSnapshot>>,
    pub effect_module_cursor: BTreeMap<String, usize>,
    pub effect_order_session: Option<u64>,
    pub effect_selection: BTreeSet<usize>,
    pub effect_selection_ids: BTreeMap<String, BTreeSet<String>>,
    pub effect_context: Option<(u64, String, usize)>,
    pub nodes: node_editor::State,
    pub key_clipboard: Option<key_selection::Clipboard>,
    pub key_marquee: Option<key_selection::Marquee>,
    pub selected_keys: BTreeSet<key_selection::KeyId>,
    pub effect_key_revision: Option<(u64, u64)>,
    pub key_context: Option<(u64, String)>,
    pub graph_scrub: bool,
    pub tangent_drag: Option<graph_tangents::Drag>,
    pub work_drag: Option<(i64, i64, u8)>,
    pub scale_drag: Option<(Layer, [f64; 2], egui::Pos2)>,
    pub graph: bool,
    pub graph_plot: Option<Rect>,
    #[cfg(test)]
    pub graph_fit_button: Option<Rect>,
    pub graph_property: String,
    pub graph_target: key_selection::TrackTarget,
    pub graph_axis: usize,
    pub effect_reveal: Option<(u64, String, String, workspace::EffectRevealIdentity, String)>,
    /// One-frame UI reveal requested by bare M in the Timeline.
    pub graph_speed: bool,
    pub graph_value_range: Option<[f64; 2]>,
    pub graph_bounds_context: Option<(
        u64,
        String,
        String,
        key_selection::TrackTarget,
        String,
        usize,
        bool,
    )>,
    pub graph_drag: Option<(String, key_selection::TrackTarget, Track, usize)>,
    pub text: Option<TextDraft>,
    pub live_layer: Option<String>,
    pub live_focus: bool,
    pub live_caret_point: Option<egui::Pos2>,
    pub live_session: u64,
    pub font_open: bool,
    pub fonts: Vec<super::font_panel::FontChoice>,
    pub fonts_loaded: bool,
    pub font_search: String,
    pub text_error: String,
}
pub(super) use aetherflow_headless::text::outlined_text;
pub(super) fn build_text(
    original: &Document,
    draft: &TextDraft,
    directory: &std::path::Path,
    frame: i64,
) -> Result<(Document, String, Option<String>), String> {
    let mut doc = original.clone();
    let id = build_text_asset(&mut doc, draft, directory)?;
    let mut layer = None;
    if draft.source.is_none() {
        let (new, Command::ReplaceDocument { document }) =
            editor::instance_at(&doc, &id, frame).map_err(|e| e.to_string())?
        else {
            unreachable!()
        };
        doc = document;
        layer = Some(new);
    }
    doc.validate().map_err(|e| e.to_string())?;
    Ok((doc, id, layer))
}

/// Author a project text source without inserting a layer into the active timeline.
pub(super) fn build_text_asset(
    doc: &mut Document,
    draft: &TextDraft,
    directory: &std::path::Path,
) -> Result<String, String> {
    let svg = outlined_text(draft, doc.composition().width, doc.composition().height)?;
    let directory = directory.to_path_buf();
    std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let path = directory.join(format!(
        "text-{}.svg",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::write(&path, svg).map_err(|e| e.to_string())?;
    let id = draft
        .source
        .clone()
        .unwrap_or_else(|| editor::unique_layer_id(doc));
    let mut item = aetherflow_headless::media::import(&path, &directory, id.clone())
        .map_err(|e| e.to_string())?;
    item.kind = "text".into();
    item.name = draft
        .content
        .lines()
        .next()
        .unwrap_or("Text")
        .chars()
        .take(60)
        .collect();
    if let Some(old) = doc.assets.iter_mut().find(|a| a.id == id) {
        *old = item;
    } else {
        doc.assets.push(item);
    }
    let mut saved = draft.clone();
    saved.source = Some(id.clone());
    let map = doc
        .extensions
        .entry("org.aetherflow.text".into())
        .or_insert_with(|| serde_json::json!({}));
    map.as_object_mut()
        .ok_or("Invalid text metadata")?
        .insert(id.clone(), serde_json::to_value(saved).unwrap());
    editor::feature(doc, "live-text.v1");
    editor::feature(doc, "project-items.v1");
    editor::feature(doc, "media-sources.v1");
    Ok(id)
}

impl Studio {
    pub(super) fn open_text_editor(&mut self, edit: bool) {
        if !self.flush_fields() {
            return;
        }
        self.authoring.text_error.clear();
        if !edit {
            if let Err(e) = self.save_text(&TextDraft::default()) {
                self.status = e;
                return;
            }
        }
        self.begin_live_text();
    }
    pub(super) fn save_text(&mut self, draft: &TextDraft) -> Result<(), String> {
        if !self.flush_fields() {
            return Err("Finish the current edit first".into());
        }
        let (doc, id, layer) = build_text(
            &self.session.snapshot().document,
            draft,
            &aetherflow_headless::media::media_directory(&self.path),
            self.frame,
        )?;
        self.replace_project(doc);
        self.project_selection = self.session.snapshot().document.composition().id.clone();
        let _ = id;
        if let Some(id) = layer {
            self.select_layer(&id);
        }
        self.alpha.tool = alpha::Tool::Select;
        Ok(())
    }
    pub(super) fn precompose_selection(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let doc = self.session.snapshot().document;
        match precompose(&doc, &self.selected_ids()) {
            Ok((id, cmd)) => {
                self.apply(vec![cmd]);
                self.select_layer(&id);
                self.status = "Selected layers moved into a pre-composition".into();
            }
            Err(e) => self.status = e,
        }
    }
    pub(super) fn graph_editor(&mut self, ui: &mut egui::Ui, doc: &Document) {
        let Some(mut layer) = self.layer() else {
            ui.label("Select an animated layer");
            return;
        };
        let fitted = self.graph_controls(ui, &layer);
        let target = self.authoring.graph_target.clone();
        if let key_selection::TrackTarget::Effect(index) = target {
            let Some(effect) = layer.effects.get(index) else {
                ui.label("Selected effect was removed");
                return;
            };
            if !effect
                .animation
                .contains_key(&self.authoring.graph_property)
            {
                let Some(property) = effect.animation.keys().next() else {
                    ui.label("Add effect keyframes to edit its value graph.");
                    return;
                };
                self.authoring.graph_property = property.clone();
            }
            let track = effect.animation[&self.authoring.graph_property].clone();
            layer.tracks = vec![track];
        } else {
            layer = aetherflow_headless::modifiers::edit_layer(&layer);
            layer.tracks.retain(|track| {
                aetherflow_headless::mask_animation::address(&track.property)
                    .is_none_or(|(_, leaf)| leaf != "path")
            });
        }
        if layer.tracks.is_empty() {
            ui.label("Add keyframes to a layer to edit its value graph.");
            return;
        }
        if !layer
            .tracks
            .iter()
            .any(|t| t.property == self.authoring.graph_property)
        {
            self.authoring.graph_property = layer.tracks[0].property.clone();
        }
        let track = layer
            .tracks
            .iter()
            .find(|t| t.property == self.authoring.graph_property)
            .unwrap()
            .clone();
        let axis = self.authoring.graph_axis;
        let speed = self.authoring.graph_speed;
        let snap_context = self.session.snapshot();
        let bounds_context = (
            snap_context.session_id,
            doc.composition().id.clone(),
            layer.id.clone(),
            target.clone(),
            track.property.clone(),
            axis,
            speed,
        );
        if self.authoring.graph_bounds_context.as_ref() != Some(&bounds_context) {
            if !fitted {
                self.authoring.graph_value_range = None;
            }
            self.authoring.graph_bounds_context = Some(bounds_context);
        }
        let is_effect = target != key_selection::TrackTarget::Layer;
        let value_scale = graph_speed::display_scale(&track.property, is_effect);
        let raw_component = |v: &serde_json::Value| {
            v.as_f64()
                .or_else(|| v.get(axis).and_then(|v| v.as_f64()))
                .unwrap_or(0.)
        };
        let component = |v: &serde_json::Value| raw_component(v) * value_scale;
        let fps = doc.composition().fps.seconds();
        let (view_start, view_span) = self.timeline_view(doc);
        let (visible_start, visible_end) = (view_start / fps, (view_start + view_span) / fps);
        let rate_scale = graph_speed::display_scale(&track.property, is_effect);
        let min = track
            .keys
            .iter()
            .map(|k| component(&k.value))
            .fold(f64::INFINITY, f64::min);
        let max = track
            .keys
            .iter()
            .map(|k| component(&k.value))
            .fold(f64::NEG_INFINITY, f64::max);
        let metadata_bounds = if let key_selection::TrackTarget::Effect(index) = target {
            layer.effects.get(index).and_then(|effect| {
                if track.property == "amount" {
                    let range = aetherflow_headless::effects::range(&effect.kind);
                    Some((*range.start(), *range.end()))
                } else if let Some((_, _, _, minimum, maximum)) =
                    aetherflow_headless::effects::parameters(&effect.kind)
                        .into_iter()
                        .find(|(id, _, _, _, _)| *id == track.property)
                {
                    Some((minimum, maximum))
                } else {
                    aetherflow_headless::plugin_api::bundled_manifest(&effect.kind)
                        .and_then(|manifest| {
                            manifest
                                .parameters
                                .iter()
                                .find(|parameter| parameter.id == track.property)
                        })
                        .and_then(|parameter| {
                            Some((
                                parameter.minimum.as_ref()?.as_f64()?,
                                parameter.maximum.as_ref()?.as_f64()?,
                            ))
                        })
                }
            })
        } else {
            None
        };
        let pad = ((max - min) * 0.15).max(0.1);
        let (mut low, mut high) = metadata_bounds
            .filter(|(low, high)| low.is_finite() && high.is_finite() && low < high)
            .unwrap_or((min - pad, max + pad));
        if speed {
            (low, high) = graph_rate_bounds(&track, rate_scale, visible_start, visible_end);
        }
        if let Some(bounds) = self.authoring.graph_value_range {
            (low, high) = (bounds[0], bounds[1]);
        }
        let frames = editor::timeline_frames(doc).unwrap_or(1).max(2);
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), (ui.available_height() - 30.).max(32.)),
            egui::Sense::click_and_drag(),
        );
        let plot = rect.shrink2(egui::vec2(0., 15.));
        self.authoring.graph_plot = Some(plot);
        ui.painter()
            .rect_filled(rect, 2., Color32::from_rgb(21, 23, 29));
        let to_screen = |frame: f64, value: f64| {
            egui::pos2(
                plot.left() + plot.width() * ((frame - view_start) / view_span) as f32,
                plot.bottom() - plot.height() * ((value - low) / (high - low)) as f32,
            )
        };
        for i in 0..=4 {
            let value = low + (high - low) * i as f64 / 4.;
            let y = to_screen(0., value).y;
            ui.painter().hline(
                plot.x_range(),
                y,
                egui::Stroke::new(0.5, Color32::from_gray(55)),
            );
            ui.painter().text(
                egui::pos2(plot.left() + 5., y),
                egui::Align2::LEFT_BOTTOM,
                format!("{value:.1}"),
                egui::FontId::monospace(10.),
                Color32::GRAY,
            );
        }
        let (tangent_preview, tangent_busy) = if speed {
            (track.clone(), false)
        } else {
            self.graph_tangents(ui, &layer, &track, plot, [low, high])
        };
        let key_point = |track: &Track, index: usize| {
            let key = &track.keys[index];
            let ordinate = if speed {
                graph_key_rate(track, index).map_or(low, |rate| rate * rate_scale)
            } else {
                component(&key.value)
            };
            to_screen(key.time.seconds() * fps, ordinate)
        };
        let key_hits: Vec<_> = track
            .keys
            .iter()
            .enumerate()
            .map(|(key_index, k)| {
                (
                    key_selection::target_key_id(
                        &layer.id,
                        target.clone(),
                        &track.property,
                        k.time,
                    ),
                    Rect::from_center_size(key_point(&track, key_index), Vec2::splat(14.)),
                )
            })
            .filter(|(_, r)| plot.contains(r.center()))
            .collect();
        let marquee_busy = if !tangent_busy {
            self.key_marquee(ui, plot, &key_hits, true)
        } else {
            false
        };
        if marquee_busy {
            self.authoring.graph_scrub = false;
            self.authoring.graph_drag = None;
        }
        if ui.input(|i| i.pointer.primary_pressed())
            && !marquee_busy
            && !tangent_busy
            && response.contains_pointer()
        {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                if let Some((_, key)) = track
                    .keys
                    .iter()
                    .enumerate()
                    .find(|(index, _)| key_point(&track, *index).distance(pos) < 10.)
                {
                    match target {
                        key_selection::TrackTarget::Layer => self.select_key(
                            &layer.id,
                            &track.property,
                            key.time,
                            ui.input(|i| i.modifiers),
                        ),
                        key_selection::TrackTarget::Effect(index) => self.select_effect_key(
                            &layer.id,
                            index,
                            &track.property,
                            key.time,
                            ui.input(|i| i.modifiers),
                        ),
                    }
                } else {
                    if !ui.input(|i| i.modifiers.shift || i.modifiers.command || i.modifiers.ctrl) {
                        self.authoring.selected_keys.clear();
                    }
                    self.authoring.graph_scrub = true;
                }
            }
        }
        if self.authoring.graph_scrub {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                self.frame = (view_start as f32
                    + ((pos.x - plot.left()) / plot.width()) * view_span as f32)
                    .round()
                    .clamp(0., (frames - 1) as f32) as i64;
                self.playing = false;
            }
            if ui.input(|i| i.pointer.primary_released() || !i.focused) {
                self.authoring.graph_scrub = false;
            }
            ui.ctx().request_repaint();
        }
        let mut preview_track = tangent_preview;
        let mut preview_selection = self.authoring.selected_keys.clone();
        if response.drag_started() && !marquee_busy && !tangent_busy && !self.authoring.graph_scrub
        {
            if let Some(pos) = ui.input(|i| i.pointer.press_origin()) {
                if let Some((index, _)) = track
                    .keys
                    .iter()
                    .enumerate()
                    .find(|(index, _)| key_point(&track, *index).distance(pos) < 10.)
                {
                    self.authoring.graph_drag =
                        Some((layer.id.clone(), target.clone(), track.clone(), index));
                }
            }
        }
        if let Some((id, _address, original, index)) =
            self.authoring
                .graph_drag
                .clone()
                .filter(|(id, address, t, _)| {
                    id == &layer.id && address == &target && t.property == track.property
                })
        {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                let frame = (view_start + ((pos.x - plot.left()) / plot.width()) as f64 * view_span)
                    .round() as i64;
                let value = if speed {
                    component(&original.keys[index].value)
                } else {
                    low + ((plot.bottom() - pos.y) / plot.height()) as f64 * (high - low)
                };
                let delta = frame
                    - (original.keys[index].time.seconds() * doc.composition().fps.seconds())
                        .round() as i64;
                let amount = value / value_scale - raw_component(&original.keys[index].value);
                let value_change = if speed {
                    None
                } else {
                    Some((track.property.as_str(), axis, amount))
                };
                if let Ok((candidate, selection)) = key_selection::moved_keys_target(
                    doc,
                    &self.authoring.selected_keys,
                    delta,
                    value_change,
                    target.clone(),
                ) {
                    preview_selection = selection;
                    if let Some(candidate_layer) =
                        candidate.composition().layers.iter().find(|l| l.id == id)
                    {
                        preview_track = match target {
                            key_selection::TrackTarget::Layer => candidate_layer
                                .tracks
                                .iter()
                                .find(|t| t.property == track.property)
                                .cloned(),
                            key_selection::TrackTarget::Effect(effect_index) => candidate_layer
                                .effects
                                .get(effect_index)
                                .and_then(|e| e.animation.get(&track.property))
                                .cloned(),
                        }
                        .unwrap_or_else(|| track.clone());
                    }
                }
                if response.drag_stopped() {
                    self.authoring.graph_drag = None;
                    if target == key_selection::TrackTarget::Layer {
                        self.shift_selected_keys(delta, value_change);
                    } else {
                        self.apply_moved_graph_keys(delta, value_change, target.clone());
                    }
                }
            }
        }

        if ui.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused) {
            self.authoring.graph_drag = None;
        }
        let stroke = egui::Stroke::new(1.5, Color32::from_rgb(171, 149, 235));
        if speed {
            let painter = ui.painter().with_clip_rect(plot);
            for along_segment in speed_samples(&preview_track, visible_start, visible_end) {
                let points: Vec<_> = along_segment
                    .filter_map(|(seconds, rate)| {
                        rate.map(|rate| to_screen(seconds * fps, rate * rate_scale))
                    })
                    .collect();
                if points.len() > 1 {
                    painter.add(egui::Shape::line(points, stroke));
                }
            }
        } else {
            let points: Vec<_> = (0..=150)
                .filter_map(|i| {
                    let frame = view_start + view_span * i as f64 / 150.;
                    let time = Time::new(
                        (frame / doc.composition().fps.seconds() * 1e6).round() as i64,
                        1_000_000,
                    )
                    .ok()?;
                    let value = if target == key_selection::TrackTarget::Layer {
                        evaluate::value(&layer, &track.property, time).ok()
                    } else {
                        aetherflow_headless::evaluate::sample(&preview_track, time).ok()
                    }?;
                    Some(to_screen(frame, component(&value)))
                })
                .collect();
            ui.painter()
                .with_clip_rect(plot)
                .add(egui::Shape::line(points, stroke));
        }
        for (key_index, key) in preview_track.keys.iter().enumerate() {
            let point = key_point(&preview_track, key_index);
            if !plot.contains(point) {
                continue;
            }
            ui.painter().with_clip_rect(plot).circle_filled(
                point,
                4.,
                if preview_selection.contains(&key_selection::target_key_id(
                    &layer.id,
                    target.clone(),
                    &track.property,
                    key.time,
                )) {
                    Color32::WHITE
                } else {
                    Color32::from_rgb(230, 201, 129)
                },
            );
        }
        let x = to_screen(self.frame as f64, 0.).x;
        ui.painter().vline(
            x,
            plot.y_range(),
            egui::Stroke::new(1., Color32::from_rgb(237, 162, 105)),
        );
        if response.clicked() && !marquee_busy && !tangent_busy {
            if let Some(pos) = response.interact_pointer_pos() {
                self.frame = (view_start as f32
                    + ((pos.x - plot.left()) / plot.width()) * view_span as f32)
                    .round()
                    .clamp(0., (frames - 1) as f32) as i64;
                self.playing = false;
            }
        }
        let axis_label = if speed {
            let units = graph_speed::units(&track.property, is_effect);
            if track.keys[0].value.is_array() {
                format!(
                    "{} speed ({units})",
                    aetherflow_headless::mask_animation::property_label(&layer, &track.property)
                )
            } else {
                format!(
                    "{} rate ({units})",
                    aetherflow_headless::mask_animation::property_label(&layer, &track.property)
                )
            }
        } else {
            aetherflow_headless::mask_animation::property_label(&layer, &track.property)
        };
        ui.painter().text(
            plot.left_top() + Vec2::new(8., 4.),
            egui::Align2::LEFT_TOP,
            axis_label,
            egui::FontId::proportional(11.),
            Color32::LIGHT_GRAY,
        );
    }
}

pub(super) fn precompose(
    doc: &Document,
    ids: &BTreeSet<String>,
) -> Result<(String, Command), String> {
    let parent = doc.composition();
    let timeline_bridges = aetherflow_headless::workflows::timeline_bridges(doc)?;
    if timeline_bridges
        .bridges
        .iter()
        .any(|bridge| bridge.target_composition == parent.id && ids.contains(&bridge.layer_id))
    {
        return Err("Disconnect the linked workflow output before pre-composing it".into());
    }
    if parent.layers.iter().any(|l| {
        parenting::link(doc, &l.id)
            .and_then(|p| p.parent)
            .is_some_and(|p| ids.contains(&l.id) != ids.contains(&p))
    }) {
        return Err("Include connected parents and children when pre-composing".into());
    }
    let indices: Vec<_> = parent
        .layer_order
        .iter()
        .enumerate()
        .filter(|(_, id)| ids.contains(*id))
        .map(|(i, _)| i)
        .collect();
    if indices.is_empty() {
        return Err("Select layers to pre-compose".into());
    }
    if indices.last().unwrap() - indices[0] + 1 != indices.len() {
        return Err("Select adjacent layers to preserve their stacking when pre-composing".into());
    }
    if parent.layers.iter().any(|l| {
        l.matte
            .as_ref()
            .is_some_and(|m| ids.contains(&l.id) != ids.contains(&m.layer))
    }) {
        return Err("Include the connected matte layers in the selection".into());
    }
    if parent
        .layers
        .iter()
        .any(|l| ids.contains(&l.id) && (l.blend != "normal" || l.scene_3d))
    {
        return Err("Pre-compose currently requires normal blend modes and 2D layers".into());
    }
    let mut next = doc.clone();
    let mut comp = parent.clone();
    comp.id = editor::unique_layer_id(&next);
    comp.name = format!("{} Pre-comp", parent.name);
    comp.layers.retain(|l| ids.contains(&l.id));
    comp.layer_order.retain(|id| ids.contains(id));
    let source = comp.id.clone();
    next.composition_mut()
        .layers
        .retain(|l| !ids.contains(&l.id));
    next.composition_mut()
        .layer_order
        .retain(|id| !ids.contains(id));
    next.compositions.push(comp);
    editor::feature(&mut next, "composition-instances.v1");
    let (id, Command::ReplaceDocument { mut document }) =
        editor::centered_instance(&next, &source).map_err(|e| e.to_string())?
    else {
        unreachable!()
    };
    let order = &mut document.composition_mut().layer_order;
    order.retain(|item| item != &id);
    order.insert(indices[0], id.clone());
    document.validate().map_err(|e| e.to_string())?;
    Ok((id, Command::ReplaceDocument { document }))
}

pub(super) fn graph_key_rate(track: &Track, index: usize) -> Option<f64> {
    if index + 1 < track.keys.len() {
        let segment = graph_speed::Segment::new(
            &track.interpolation,
            &track.keys[index],
            &track.keys[index + 1],
        )?;
        segment.rate(0.)
    } else if index > 0 {
        let segment = graph_speed::Segment::new(
            &track.interpolation,
            &track.keys[index - 1],
            &track.keys[index],
        )?;
        segment.rate(1.)
    } else {
        Some(0.)
    }
}
fn speed_samples(
    track: &Track,
    start: f64,
    end: f64,
) -> impl Iterator<Item = impl Iterator<Item = (f64, Option<f64>)>> + '_ {
    let first = track
        .keys
        .partition_point(|key| key.time.seconds() < start)
        .saturating_sub(1);
    let last = track.keys.partition_point(|key| key.time.seconds() <= end);
    let keys = &track.keys[first..(last + 1).min(track.keys.len())];
    let samples = (1200 / keys.len().saturating_sub(1).max(1)).clamp(1, 32);
    keys.windows(2).filter_map(move |pair| {
        let segment = graph_speed::Segment::new(&track.interpolation, &pair[0], &pair[1])?;
        let duration = segment.end - segment.start;
        if duration <= 0. {
            return None;
        }
        let left = segment.start.max(start);
        let right = segment.end.min(end);
        if left >= right {
            return None;
        }
        Some((0..=samples).map(move |step| {
            let seconds = left + (right - left) * step as f64 / samples as f64;
            (seconds, segment.rate((seconds - segment.start) / duration))
        }))
    })
}
fn graph_rate_bounds(track: &Track, scale: f64, start: f64, end: f64) -> (f64, f64) {
    let mut low = 0.0_f64;
    let mut high = 0.0_f64;
    for (_, rate) in speed_samples(track, start, end).flatten() {
        if let Some(rate) = rate {
            low = low.min(rate * scale);
            high = high.max(rate * scale);
        }
    }
    let padding = ((high - low) * 0.15).max(0.1);
    (low - padding, high + padding)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn graphable_mask_track(track: &Track) -> bool {
        aetherflow_headless::mask_animation::address(&track.property)
            .is_none_or(|(_, leaf)| leaf != "path")
    }

    #[test]
    fn mask_path_tracks_are_filtered_and_mask_scalar_labels_resolve() {
        let path = Track {
            property: aetherflow_headless::mask_animation::property("mask-1", "path"),
            interpolation: "linear".into(),
            keys: vec![],
        };
        let opacity = Track {
            property: aetherflow_headless::mask_animation::property("mask-1", "opacity"),
            interpolation: "linear".into(),
            keys: vec![],
        };
        assert!(!graphable_mask_track(&path));
        assert!(graphable_mask_track(&opacity));

        let mut layer = aetherflow_headless::editor::demo().composition().layers[0].clone();
        layer.masks.push(aetherflow_headless::document::Mask {
            id: Some("mask-1".into()),
            name: Some("Hero matte".into()),
            shape: aetherflow_headless::document::Shape {
                kind: "rectangle".into(),
                points: vec![[0., 0.], [1., 1.]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.,
            feather: 0.,
            expansion: 0.,
        });
        assert_eq!(
            aetherflow_headless::mask_animation::property_label(&layer, &opacity.property),
            "Hero matte · Opacity"
        );
    }

    #[test]
    fn graph_editor_does_not_select_or_sample_path_only_tracks() {
        let mut s = studio();
        let mut document = s.session.snapshot().document;
        let layer = &mut document.composition_mut().layers[0];
        let layer_id = layer.id.clone();
        layer.tracks.clear();
        layer.masks.push(aetherflow_headless::document::Mask {
            id: Some("mask-path-only".into()),
            name: Some("Path matte".into()),
            shape: aetherflow_headless::document::Shape {
                kind: "bezier".into(),
                points: vec![[0., 0.], [0., 0.], [1., 0.], [1., 1.], [1., 1.], [0., 1.]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.,
            feather: 0.,
            expansion: 0.,
        });
        layer.tracks.push(Track {
            property: aetherflow_headless::mask_animation::property("mask-path-only", "path"),
            interpolation: "linear".into(),
            keys: vec![aetherflow_headless::document::Key {
                time: Time::new(0, 1).unwrap(),
                value: aetherflow_headless::mask_animation::path_value(&layer.masks[0].shape)
                    .unwrap(),
                tangents: None,
            }],
        });
        layer.tracks.push(Track {
            property: "opacity".into(),
            interpolation: "linear".into(),
            keys: vec![aetherflow_headless::document::Key {
                time: Time::new(0, 1).unwrap(),
                value: serde_json::json!(1.0),
                tangents: None,
            }],
        });
        editor::feature(&mut document, "shape-masks.v1");
        editor::feature(&mut document, "bezier-paths.v1");
        editor::feature(
            &mut document,
            aetherflow_headless::mask_animation::FEATURE_IDENTITIES,
        );
        editor::feature(
            &mut document,
            aetherflow_headless::mask_animation::FEATURE_ANIMATED,
        );
        s.replace_project(document);
        s.select_layer(&layer_id);
        s.authoring.graph_property =
            aetherflow_headless::mask_animation::property("mask-path-only", "path");
        let ctx = egui::Context::default();
        graph_frame(&mut s, &ctx, vec![]);
        assert_eq!(
            s.authoring.graph_property, "opacity",
            "the path-only mask track is not selected as a scalar graph track"
        );
        assert!(s.authoring.graph_plot.is_some());
    }

    fn studio() -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.sync_fields();
        s
    }
    fn graph_frame(s: &mut Studio, ctx: &egui::Context, events: Vec<egui::Event>) {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(700., 400.),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                let doc = s.session.snapshot().document;
                s.graph_editor(ui, &doc);
            },
        );
        out.textures_delta.clear();
    }
    #[test]
    fn fit_selected_keys_zooms_shared_timeline_without_document_edits() {
        let mut s = studio();
        let mut doc = s.session.snapshot().document;
        let layer_id = doc.composition().layers[0].id.clone();
        let frames = [1_i64, 24, 55];
        let values = [0.2, 0.5, 0.9];
        let keys = frames
            .into_iter()
            .zip(values)
            .map(|(frame, value)| aetherflow_headless::document::Key {
                time: evaluate::frame_time(doc.composition(), frame).unwrap(),
                value: serde_json::json!(value),
                tangents: None,
            })
            .collect();
        doc.composition_mut().layers[0].tracks = vec![Track {
            property: "opacity".into(),
            interpolation: "linear".into(),
            keys,
        }];
        s.replace_project(doc);
        s.select_layer(&layer_id);
        let target_time =
            evaluate::frame_time(s.session.snapshot().document.composition(), 55).unwrap();
        s.authoring
            .selected_keys
            .insert(key_selection::key_id(&layer_id, "opacity", target_time));
        let before = s.session.snapshot().document;
        let selection = s.authoring.selected_keys.clone();
        let ctx = egui::Context::default();
        graph_frame(&mut s, &ctx, vec![]);
        let rect = s
            .authoring
            .graph_fit_button
            .expect("Fit Selected Keys control");
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        graph_frame(
            &mut s,
            &ctx,
            vec![
                egui::Event::PointerMoved(rect.center()),
                button(rect.center(), true),
            ],
        );
        graph_frame(&mut s, &ctx, vec![button(rect.center(), false)]);
        assert!(
            (s.time_view.start - 55.).abs() < 4.,
            "fit should center the selected time in the shared Timeline view: {}",
            s.time_view.start
        );
        let bounds = s.authoring.graph_value_range.expect("fit vertical bounds");
        assert!(
            bounds[0] <= 90.0 && bounds[1] >= 90.0,
            "opacity is displayed as percent, so the selected key is 90%: {bounds:?}"
        );
        assert_eq!(
            s.session.snapshot().document,
            before,
            "fitting is a viewport action"
        );
        assert_eq!(s.authoring.selected_keys, selection);
    }

    #[test]
    fn speed_graph_drag_preserves_key_values_and_undo_restores_time() {
        let mut s = studio();
        let mut doc = s.session.snapshot().document;
        let last = evaluate::frame_time(doc.composition(), 30).unwrap();
        let layer = &mut doc.composition_mut().layers[0];
        let layer_id = layer.id.clone();
        layer.tracks = vec![Track {
            property: "opacity".into(),
            interpolation: "linear".into(),
            keys: vec![
                aetherflow_headless::document::Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0),
                    tangents: None,
                },
                aetherflow_headless::document::Key {
                    time: last,
                    value: serde_json::json!(1),
                    tangents: None,
                },
            ],
        }];
        let before_keys = layer.tracks[0].keys.clone();
        s.replace_project(doc);
        s.select_layer(&layer_id);
        s.sync_fields();
        s.authoring.graph_speed = true;
        let before = s.session.snapshot().document;
        let ctx = egui::Context::default();
        graph_frame(&mut s, &ctx, vec![]);
        graph_frame(&mut s, &ctx, vec![]);
        let plot = s.authoring.graph_plot.unwrap();
        let start = egui::pos2(plot.left() + 1., plot.top() + plot.height() * 0.15 / 1.3);
        let end = egui::pos2(plot.left() + plot.width() * 0.1, plot.center().y);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        graph_frame(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        graph_frame(&mut s, &ctx, vec![egui::Event::PointerMoved(end)]);
        graph_frame(&mut s, &ctx, vec![button(end, false)]);
        let keys = s.layer().unwrap().tracks[0].keys.clone();
        assert!(keys[0].time.compare(before_keys[0].time).is_gt());
        assert_eq!(
            keys.iter().map(|k| &k.value).collect::<Vec<_>>(),
            before_keys.iter().map(|k| &k.value).collect::<Vec<_>>()
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
    }

    #[test]
    fn graph_background_scrubs_continuously_before_release() {
        let mut s = studio();
        let ctx = egui::Context::default();
        graph_frame(&mut s, &ctx, vec![]);
        graph_frame(&mut s, &ctx, vec![]);
        let plot = s.authoring.graph_plot.unwrap();
        let a = egui::pos2(plot.left() + plot.width() * 0.3, plot.center().y);
        let b = egui::pos2(plot.left() + plot.width() * 0.7, plot.center().y);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        graph_frame(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(a), button(a, true)],
        );
        let first = s.frame;
        graph_frame(&mut s, &ctx, vec![egui::Event::PointerMoved(b)]);
        assert!(s.frame > first);
        assert!(s.authoring.graph_scrub);
        graph_frame(&mut s, &ctx, vec![button(b, false)]);
        assert!(!s.authoring.graph_scrub);
    }
    #[test]
    fn graph_drag_changes_time_and_value_in_one_undo_step() {
        let mut s = studio();
        let mut doc = s.session.snapshot().document;
        let end = evaluate::frame_time(doc.composition(), 30).unwrap();
        let layer = &mut doc.composition_mut().layers[0];
        let id = layer.id.clone();
        layer.tracks = vec![Track {
            property: "opacity".into(),
            interpolation: "linear".into(),
            keys: vec![
                aetherflow_headless::document::Key {
                    tangents: None,
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.),
                },
                aetherflow_headless::document::Key {
                    tangents: None,
                    time: end,
                    value: serde_json::json!(1.),
                },
            ],
        }];
        s.replace_project(doc);
        s.select_layer(&id);
        s.sync_fields();
        let before = s.session.snapshot().document;
        let ctx = egui::Context::default();
        graph_frame(&mut s, &ctx, vec![]);
        graph_frame(&mut s, &ctx, vec![]);
        let plot = s.authoring.graph_plot.unwrap();
        let start = egui::pos2(plot.left(), plot.bottom() - plot.height() * 0.15 / 1.3);
        let target = egui::pos2(plot.left() + plot.width() * 0.1, plot.center().y);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        graph_frame(
            &mut s,
            &ctx,
            vec![egui::Event::PointerMoved(start), button(start, true)],
        );
        graph_frame(&mut s, &ctx, vec![egui::Event::PointerMoved(target)]);
        graph_frame(&mut s, &ctx, vec![button(target, false)]);
        let after = s.session.snapshot().document;
        assert_ne!(after, before);
        let track = &s.layer().unwrap().tracks[0];
        assert!(track
            .keys
            .iter()
            .any(|k| (k.value.as_f64().unwrap() - 0.5).abs() < 0.01));
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn middle_drag_zooms_and_completed_shape_returns_to_selection() {
        let mut s = studio();
        let ctx = egui::Context::default();
        let run = |s: &mut Studio, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(500., 300.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let rect = ui.max_rect();
                    s.ux.viewer_rect = Some(rect);
                    s.viewer_tool_events(ui, &ctx, rect, 1.);
                },
            );
            out.textures_delta.clear();
        };
        run(&mut s, vec![]);
        run(&mut s, vec![]);
        let zoom = s.zoom;
        let event = |pos, button, pressed| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Default::default(),
        };
        run(
            &mut s,
            vec![
                event(egui::pos2(100., 100.), egui::PointerButton::Middle, true),
                egui::Event::PointerMoved(egui::pos2(100., 70.)),
                event(egui::pos2(100., 70.), egui::PointerButton::Middle, false),
            ],
        );
        assert!(s.zoom > zoom);
        assert!(s.ux.middle_zoom.is_none());
        s.deselect_layers();
        s.alpha.tool = alpha::Tool::Rectangle;
        let count = s.session.snapshot().document.assets.len();
        run(
            &mut s,
            vec![
                event(egui::pos2(40., 40.), egui::PointerButton::Primary, true),
                event(egui::pos2(100., 100.), egui::PointerButton::Primary, false),
            ],
        );
        assert!(s.alpha.tool == alpha::Tool::Select);
        assert_eq!(s.session.snapshot().document.assets.len(), count + 1);
    }
    #[test]
    fn precomposition_preserves_rendered_pixels_and_undo() {
        let mut doc = editor::demo();
        doc.composition_mut().width = 160;
        doc.composition_mut().height = 90;
        let ids = doc.composition().layer_order.iter().cloned().collect();
        let (_, command) = precompose(&doc, &ids).unwrap();
        let mut session = Session::new(doc.clone()).unwrap();
        session.apply(session.revision(), &[command]).unwrap();
        let nested = session.snapshot().document;
        for frame in [0, 12, 24] {
            let a = render::at_frame(&doc, frame).unwrap();
            let b = render::at_frame(&nested, frame).unwrap();
            assert_eq!(a.pixels, b.pixels);
        }
        session.undo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, doc);
    }
    #[test]
    fn text_is_outlined_and_renders_without_a_font_database() {
        let draft = TextDraft {
            content: "Aether & Flow".into(),
            size: 28.,
            ..Default::default()
        };
        let svg = outlined_text(&draft, 400, 100).unwrap();
        assert!(!svg.contains("<text"));
        assert!(svg.contains("<path"));
        let tree =
            resvg::usvg::Tree::from_data_nested(svg.as_bytes(), &resvg::usvg::Options::default())
                .unwrap();
        let mut image = resvg::tiny_skia::Pixmap::new(400, 100).unwrap();
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::identity(),
            &mut image.as_mut(),
        );
        assert!(image.data().chunks_exact(4).any(|p| p[3] > 0));
    }

    #[test]
    #[ignore = "requires a native GPU and system font; invoked by GPU validation"]
    fn authored_outlined_text_survives_document_roundtrip_and_renders_resident() {
        static NEXT_TEMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let index = NEXT_TEMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "aetherflow-authored-gpu-text-{}-{index}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).unwrap();
        struct DropDirectory(std::path::PathBuf);
        impl Drop for DropDirectory {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = DropDirectory(directory.clone());

        let mut source = aetherflow_headless::editor::blank();
        source.composition_mut().width = 128;
        source.composition_mut().height = 48;
        let draft = TextDraft {
            content: "Aether GPU".into(),
            size: 18.0,
            color: [220, 90, 30, 211],
            stroke_width: 0.75,
            stroke: [20, 40, 80, 173],
            ..Default::default()
        };
        let (authored, _, layer_id) = build_text(&source, &draft, &directory, 0).unwrap();
        let layer_id = layer_id.expect("new text authoring creates a layer instance");
        let bytes = serde_json::to_vec(&authored).unwrap();
        let authored: aetherflow_headless::document::Document =
            serde_json::from_slice(&bytes).unwrap();
        authored.validate().unwrap();
        let time = aetherflow_headless::document::Time::new(3, 24).unwrap();

        for bits in [8, 16, 32] {
            let mut doc = authored.clone();
            aetherflow_headless::precision::set(&mut doc, bits).unwrap();
            doc.validate().unwrap();
            aetherflow_headless::render::reset_cpu_pixel_path_counters();
            let frame =
                aetherflow_headless::render::at_time_gpu_cancelable(&doc, time, &|| false).unwrap();
            assert_eq!(
                (
                    frame.width(),
                    frame.height(),
                    frame.time(),
                    frame.depth(),
                    frame.hdr()
                ),
                (128, 48, time, bits as u8, bits == 32)
            );
            let pixels = frame.readback_image().unwrap().pixels;
            assert!(pixels.iter().any(|pixel| pixel[3] > 0.0));
            assert_eq!(
                aetherflow_headless::render::cpu_pixel_path_counters(),
                aetherflow_headless::render::CpuPixelPathCounters::default(),
                "authored outlined text must use no CPU pixel conversion during render"
            );
            assert!(doc.assets.iter().any(|item| {
                item.kind == "text"
                    && item.path.as_deref().is_some_and(|path| {
                        std::path::Path::new(path)
                            .extension()
                            .and_then(|value| value.to_str())
                            .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
                    })
            }));
            assert!(doc
                .composition()
                .layers
                .iter()
                .any(|layer| layer.id == layer_id));
        }
    }
}
