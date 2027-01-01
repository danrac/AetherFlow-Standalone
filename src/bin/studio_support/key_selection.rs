use super::*;
use std::collections::BTreeSet;
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TrackTarget {
    #[default]
    Layer,
    Effect(usize),
}
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeyId {
    pub layer: String,
    pub target: TrackTarget,
    pub property: String,
    pub time_num: i64,
    pub time_den: i64,
}
pub fn key_id(layer: &str, property: &str, time: Time) -> KeyId {
    target_key_id(layer, TrackTarget::Layer, property, time)
}
pub fn effect_key_id(layer: &str, effect: usize, property: &str, time: Time) -> KeyId {
    target_key_id(layer, TrackTarget::Effect(effect), property, time)
}
pub fn target_key_id(layer: &str, target: TrackTarget, property: &str, time: Time) -> KeyId {
    KeyId {
        layer: layer.into(),
        target,
        property: property.into(),
        time_num: time.num,
        time_den: time.den,
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KeyEaseAction { Linear, Hold, EasyEase, EaseIn, EaseOut, Inherit }
impl KeyEaseAction {
    pub(super) const ACTIONS: [(Self, &'static str); 6] = [
        (Self::Linear, "Linear"), (Self::Hold, "Hold"),
        (Self::EasyEase, "Easy Ease"), (Self::EaseIn, "Easy Ease In"),
        (Self::EaseOut, "Easy Ease Out"), (Self::Inherit, "Use Track Default"),
    ];
}
/// Change only explicitly selected keys, rejecting the whole operation on stale
/// identifiers or tracks with an integrated/discrete interpolation contract.
pub(super) fn eased_keys(doc: &Document, selected: &BTreeSet<KeyId>, action: KeyEaseAction)
    -> Result<Document, String>
{
    use aetherflow_headless::document::TemporalMode;
    if selected.is_empty() { return Err("Select keyframes first".into()); }
    let mut next = aetherflow_headless::modifiers::edit_document(doc);
    for id in selected {
        if id.property==aetherflow_headless::text_animation::PROPERTY {return Err("Source Text keys are discrete Hold keys".into());}
        let layer = next.composition_mut().layers.iter_mut().find(|l| l.id == id.layer)
            .ok_or("Selected keyframe layer no longer exists")?;
        let track = match id.target {
            TrackTarget::Layer => layer.tracks.iter_mut().find(|t| t.property == id.property),
            TrackTarget::Effect(index) => {
                let e = layer.effects.get_mut(index).ok_or("Selected effect no longer exists")?;
                if aetherflow_headless::effects::parameter_requires_hold(&e.kind, &id.property)
                    || (e.kind == "particles" && id.property == "rate") {
                    return Err("Selected effect requires a track-wide interpolation mode".into());
                }
                e.animation.get_mut(&id.property)
            }
        }.ok_or("Selected keyframe track no longer exists")?;
        let key = track.keys.iter_mut().find(|k| k.time.num == id.time_num && k.time.den == id.time_den)
            .ok_or("Selected keyframe no longer exists")?;
        let mut t = key.tangents.unwrap_or_default();
        match action {
            KeyEaseAction::Linear => {
                t.incoming_mode = Some(TemporalMode::Linear);
                t.outgoing_mode = Some(TemporalMode::Linear);
            }
            KeyEaseAction::Hold => t.outgoing_mode = Some(TemporalMode::Hold),
            KeyEaseAction::EasyEase | KeyEaseAction::EaseIn | KeyEaseAction::EaseOut => {
                if action != KeyEaseAction::EaseOut {
                    t.incoming = [1./3., 0.];
                    t.incoming_mode = Some(TemporalMode::Bezier);
                }
                if action != KeyEaseAction::EaseIn {
                    t.outgoing = [1./3., 0.];
                    t.outgoing_mode = Some(TemporalMode::Bezier);
                }
            }
            KeyEaseAction::Inherit => { t.incoming_mode = None; t.outgoing_mode = None; }
        }
        if action != KeyEaseAction::Inherit || key.tangents.is_some() {
            key.tangents = Some(t);
        }
    }
    if action != KeyEaseAction::Inherit {
        editor::feature(&mut next, "weighted-tangents.v1");
        editor::feature(&mut next, "per-key-interpolation.v1");
    }
    aetherflow_headless::modifiers::finish_edit(&mut next).map_err(|e| e.to_string())?;
    next.validate().map_err(|e| e.to_string())?;
    Ok(next)
}
#[derive(Clone)]
pub struct Clipboard {
    session: u64,
    composition: String,
    start: Time,
    sources: Vec<String>,
    layers: Vec<(String, Vec<aetherflow_headless::document::Track>)>,
    effect: Option<EffectKeyClipboard>,
}
#[derive(Clone)]
struct EffectKeyClipboard {
    kind: String,
    plugin_id: Option<String>,
    tracks: Vec<aetherflow_headless::document::Track>,
}
pub struct Marquee {
    subtract: bool,
    origin: egui::Pos2,
    base: BTreeSet<KeyId>,
    context: (u64, u64, String, bool),
}
impl Studio {
    pub(super) fn ease_selected_keys(&mut self, action: KeyEaseAction) {
        if self.dialog_open() || !self.flush_fields() { return; }
        self.reconcile_effect_key_targets();
        let snap = self.session.snapshot();
        let selected = self.authoring.selected_keys.clone();
        match eased_keys(&snap.document, &selected, action) {
            Ok(document) if document != snap.document => {
                self.apply(vec![Command::ReplaceDocument { document }]);
                self.authoring.selected_keys = selected;
                self.rebind_effect_key_revision();
                self.playing = false;
            }
            Ok(_) => {}
            Err(error) => self.status = error,
        }
    }
    /// The caller decides whether the clicked key already belongs to selection.
    pub(super) fn key_ease_menu(&mut self, ui: &mut egui::Ui) {
        if self.authoring.selected_keys.iter().any(|k|k.property=="position"&&k.target==TrackTarget::Layer){
            if ui.button("Show Motion Path").clicked(){self.authoring.spatial_path.enabled=true;ui.close();}
            if ui.button("Clear selected spatial handles").clicked(){self.clear_selected_spatial_handles();ui.close();}
            ui.separator();
        }

        for (action, label) in KeyEaseAction::ACTIONS {
            if ui.button(label).clicked() {
                self.ease_selected_keys(action);
                ui.close();
            }
        }
    }
    pub(super) fn rebind_effect_key_revision(&mut self) {
        let snapshot = self.session.snapshot();
        self.authoring.effect_key_revision = Some((snapshot.session_id, snapshot.revision));
    }
    pub(super) fn reconcile_effect_key_targets(&mut self) {
        let snapshot = self.session.snapshot();
        let revision = (snapshot.session_id, snapshot.revision);
        if self
            .authoring
            .effect_key_revision
            .is_some_and(|previous| previous != revision)
        {
            self.authoring
                .selected_keys
                .retain(|key| key.target == TrackTarget::Layer);
            if self
                .key_drag
                .as_ref()
                .is_some_and(|drag| drag.target != TrackTarget::Layer)
            {
                self.key_drag = None;
            }
            if matches!(self.authoring.graph_target, TrackTarget::Effect(_)) {
                self.authoring.graph_target = TrackTarget::Layer;
                if let Some(layer) = snapshot
                    .document
                    .composition()
                    .layers
                    .iter()
                    .find(|layer| layer.id == self.selected)
                {
                    if let Some(track) = aetherflow_headless::modifiers::edit_layer(layer)
                        .tracks
                        .first()
                    {
                        self.authoring.graph_property = track.property.clone();
                    }
                }
            }
        }
        self.authoring.effect_key_revision = Some(revision);
    }
    pub(super) fn copy_keyframes(&mut self) -> bool {
        self.reconcile_effect_key_targets();
        if !self.flush_fields() {
            return false;
        }
        self.reconcile_effect_key_targets();
        let snap = self.session.snapshot();
        let view = aetherflow_headless::modifiers::edit_document(&snap.document);
        let c = view.composition();
        if self
            .authoring
            .selected_keys
            .iter()
            .any(|key| key.target != TrackTarget::Layer)
        {
            let mut target = None;
            let mut selected = Vec::new();
            for key in &self.authoring.selected_keys {
                let TrackTarget::Effect(index) = &key.target else {
                    self.status = "Copy one effect's keyframes at a time".into();
                    return false;
                };
                let index = *index;
                let current = (key.layer.as_str(), index);
                if target.is_some_and(|previous| previous != current) {
                    self.status = "Copy one effect's keyframes at a time".into();
                    return false;
                }
                target = Some(current);
                selected.push(key);
            }
            let Some((layer_id, effect_index)) = target else {
                self.status = "Select keyframes to copy".into();
                return false;
            };
            let Some(effect) = c
                .layers
                .iter()
                .find(|layer| layer.id == layer_id)
                .and_then(|layer| layer.effects.get(effect_index))
            else {
                self.status = "The selected effect no longer exists".into();
                return false;
            };
            let tracks: Vec<_> = effect
                .animation
                .values()
                .filter_map(|track| {
                    let mut copied = track.clone();
                    copied.keys.retain(|key| {
                        selected.iter().any(|selected| {
                            selected.property == track.property
                                && selected.time_num == key.time.num
                                && selected.time_den == key.time.den
                        })
                    });
                    (!copied.keys.is_empty()).then_some(copied)
                })
                .collect();
            if tracks.iter().map(|track| track.keys.len()).sum::<usize>() != selected.len() {
                self.status = "The selected effect keys are stale".into();
                return false;
            }
            let Some(start) = tracks
                .iter()
                .flat_map(|track| track.keys.iter().map(|key| key.time))
                .min_by(|a, b| a.compare(*b))
            else {
                self.status = "Select keyframes to copy".into();
                return false;
            };
            let plugin_id = aetherflow_headless::plugin_api::external_effect_manifest(&effect.kind)
                .map(|manifest| manifest.id);
            let mut tracks = tracks;
            for track in &mut tracks {
                for key in &mut track.keys {
                    match evaluate::subtract_time(key.time, start) {
                        Ok(relative) => key.time = relative,
                        Err(error) => {
                            self.status = error.to_string();
                            return false;
                        }
                    }
                }
            }
            self.authoring.key_clipboard = Some(Clipboard {
                session: snap.session_id,
                composition: c.id.clone(),
                start,
                sources: vec![layer_id.to_owned()],
                layers: Vec::new(),
                effect: Some(EffectKeyClipboard {
                    kind: effect.kind.clone(),
                    plugin_id,
                    tracks,
                }),
            });
            self.authoring.effect_clipboard = None;
            self.ux.clipboard = None;
            self.status = "Effect keyframes copied".into();
            return true;
        }
        let layers: Vec<_> = c
            .layer_order
            .iter()
            .rev()
            .filter_map(|id| c.layers.iter().find(|l| &l.id == id))
            .filter_map(|l| {
                let tracks: Vec<_> = l
                    .tracks
                    .iter()
                    .filter_map(|t| {
                        let mut t = t.clone();
                        t.keys
                            .retain(|k| self.selected_key(&l.id, &t.property, k.time));
                        (!t.keys.is_empty()).then_some(t)
                    })
                    .collect();
                (!tracks.is_empty()).then_some((l.id.clone(), tracks))
            })
            .collect();
        let sources: Vec<_> = c
            .layer_order
            .iter()
            .rev()
            .filter(|id| layers.iter().any(|(layer, _)| layer == *id))
            .cloned()
            .collect();
        let Some(start) = layers
            .iter()
            .flat_map(|(_, ts)| ts.iter().flat_map(|t| t.keys.iter().map(|k| k.time)))
            .min_by(|a, b| a.compare(*b))
        else {
            self.status = "Select keyframes to copy".into();
            return false;
        };
        self.authoring.key_clipboard = Some(Clipboard {
            session: snap.session_id,
            composition: c.id.clone(),
            start,
            sources,
            layers,
            effect: None,
        });
        self.authoring.effect_clipboard = None;
        self.ux.clipboard = None;
        self.status = "Keyframes copied".into();
        true
    }
    pub(super) fn cut_selected_keyframes(&mut self) {
        if self.copy_keyframes() {
            self.delete_selected_keys();
            self.status = "Keyframes cut".into();
        }
    }
    pub(super) fn paste_keyframes(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let Some(clip) = self.authoring.key_clipboard.clone() else {
            return;
        };
        let snap = self.session.snapshot();
        if let Some(effect_clip) = &clip.effect {
            let selected_target_revision = self.authoring.effect_key_revision;
            self.reconcile_effect_key_targets();
            if selected_target_revision != Some((snap.session_id, snap.revision))
                || self.authoring.effect_key_revision != Some((snap.session_id, snap.revision))
                || self.authoring.graph_target == TrackTarget::Layer
            {
                self.status = "Select a current effect parameter row before pasting".into();
                return;
            }
            let target = match self.authoring.graph_target {
                TrackTarget::Effect(index) => index,
                TrackTarget::Layer => return,
            };
            match pasted_effect_keys(
                &snap.document,
                effect_clip,
                &self.selected,
                target,
                &self.authoring.graph_property,
                self.time(),
            ) {
                Ok((doc, selection)) => {
                    let before = self.session.revision();
                    self.replace_project(doc);
                    if self.session.revision() != before {
                        self.authoring.selected_keys = selection;
                        self.authoring.key_context =
                            Some((snap.session_id, snap.document.composition().id.clone()));
                        self.rebind_effect_key_revision();
                        self.status = "Effect keyframes pasted at playhead".into();
                    }
                }
                Err(error) => self.status = error,
            }
            return;
        }
        let selected = self.selected_ids();
        let mut targets: Vec<_> = snap
            .document
            .composition()
            .layer_order
            .iter()
            .rev()
            .filter(|id| selected.contains(*id))
            .cloned()
            .collect();
        if !targets.is_empty()
            && clip.sources.len() > 1
            && snap.session_id == clip.session
            && snap.document.composition().id == clip.composition
            && targets
                .iter()
                .all(|id| clip.sources.iter().any(|source| source == id))
        {
            targets = clip.sources.clone();
        }
        match pasted_keys(&snap.document, &clip, &targets, self.time()) {
            Ok((doc, selection)) => {
                let before = self.session.revision();
                self.replace_project(doc);
                if self.session.revision() != before {
                    self.authoring.selected_keys = selection;
                    self.authoring.key_context =
                        Some((snap.session_id, snap.document.composition().id.clone()));
                    self.status = "Keyframes pasted at playhead".into();
                }
            }
            Err(e) => self.status = e,
        }
    }
    /// Shift-drag on empty time space adds visible keys; it never edits key values or time.
    pub(super) fn key_marquee(
        &mut self,
        ui: &mut egui::Ui,
        bounds: Rect,
        hits: &[(KeyId, Rect)],
        graph: bool,
    ) -> bool {
        let snap = self.session.snapshot();
        let context = (
            snap.session_id,
            snap.revision,
            snap.document.composition().id.clone(),
            graph,
        );
        if self
            .authoring
            .key_marquee
            .as_ref()
            .is_some_and(|m| m.context != context)
        {
            self.authoring.key_marquee = None;
        }
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if ui.input(|i| i.modifiers.shift && i.pointer.primary_pressed())
            && pointer.is_some_and(|p| {
                bounds.intersect(ui.clip_rect()).contains(p)
                    && ui.ctx().layer_id_at(p) == Some(ui.layer_id())
                    && !hits.iter().any(|(_, r)| r.contains(p))
            })
            && self.flush_fields()
        {
            self.authoring.key_marquee = Some(Marquee {
                subtract: ui.input(|i| i.modifiers.ctrl),
                origin: pointer.unwrap(),
                base: self.authoring.selected_keys.clone(),
                context,
            });
            self.playing = false;
            self.authoring.inline_effect_focus = false;
        }
        let Some(m) = &self.authoring.key_marquee else {
            return false;
        };
        if ui.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused) {
            self.authoring.selected_keys = m.base.clone();
            self.authoring.key_marquee = None;
            return true;
        }
        if let Some(p) = pointer {
            let rect = Rect::from_two_pos(m.origin, p)
                .intersect(bounds)
                .intersect(ui.clip_rect());
            let mut selected = m.base.clone();
            for (id, _) in hits.iter().filter(|(_, r)| r.intersects(rect)) {
                if m.subtract {
                    selected.remove(id);
                } else {
                    selected.insert(id.clone());
                }
            }
            self.authoring.selected_keys = selected;
            self.authoring.key_context =
                Some((snap.session_id, snap.document.composition().id.clone()));
            ui.painter().with_clip_rect(bounds).rect(
                rect,
                0.,
                Color32::from_rgba_unmultiplied(140, 120, 215, 35),
                egui::Stroke::new(1., Color32::LIGHT_BLUE),
                egui::StrokeKind::Inside,
            );
            ui.ctx().request_repaint();
        }
        if ui.input(|i| i.pointer.primary_released()) {
            let subtract = self
                .authoring
                .key_marquee
                .take()
                .is_some_and(|m| m.subtract);
            if subtract {
                return true;
            }
            let layers: BTreeSet<_> = self
                .authoring
                .selected_keys
                .iter()
                .map(|k| k.layer.clone())
                .collect();
            if let Some(id) = layers.first() {
                self.select_layer(id);
                self.ux.selected = layers;
            }
        }
        true
    }
    pub(super) fn select_key(
        &mut self,
        layer: &str,
        property: &str,
        time: Time,
        mods: egui::Modifiers,
    ) {
        if !self.flush_fields() {
            return;
        }
        if self.selected != layer {
            self.select_layer(layer);
        }
        self.authoring.shape_key=None;
        self.authoring.reveal_shape_key=false;
        self.authoring.inline_effect_focus = false;
        let id = key_id(layer, property, time);
        if mods.command || mods.shift {
            if !self.authoring.selected_keys.remove(&id) {
                self.authoring.selected_keys.insert(id);
            }
        } else if !self.authoring.selected_keys.contains(&id) {
            self.authoring.selected_keys.clear();
            self.authoring.selected_keys.insert(id);
        }
        self.authoring.key_context = Some((
            self.session.snapshot().session_id,
            self.session.snapshot().document.composition().id.clone(),
        ));
        self.remember_graph_key_focus(layer,property,mods);
        self.authoring.graph_property = property.into();
        self.authoring.graph_target = TrackTarget::Layer;
    }
    /// Shift addresses the entire visible coincident stack as one toggle.
    /// A partially selected stack is completed (not inverted); an entirely
    /// selected stack is removed. Focus remains the original nearest winner.
    pub(super) fn select_coincident_graph_keys(
        &mut self,
        layer: &str,
        property: &str,
        coincident: &BTreeSet<KeyId>,
        mods: egui::Modifiers,
    ) {
        if !self.flush_fields() { return; }
        if self.selected != layer { self.select_layer(layer); }
        self.authoring.shape_key=None;
        self.authoring.reveal_shape_key=false;
        self.authoring.inline_effect_focus = false;
        if coincident.iter().all(|id| self.authoring.selected_keys.contains(id)) {
            self.authoring.selected_keys.retain(|id| !coincident.contains(id));
        } else {
            self.authoring.selected_keys.extend(coincident.iter().cloned());
        }
        self.authoring.key_context = Some((
            self.session.snapshot().session_id,
            self.session.snapshot().document.composition().id.clone(),
        ));
        self.remember_graph_key_focus(layer,property,mods);
        self.authoring.graph_property = property.into();
        self.authoring.graph_target = TrackTarget::Layer;
    }
    pub(super) fn select_effect_key(
        &mut self,
        layer: &str,
        effect: usize,
        property: &str,
        time: Time,
        mods: egui::Modifiers,
    ) {
        if !self.flush_fields() {
            return;
        }
        self.authoring.shape_key=None;
        self.authoring.reveal_shape_key=false;
        if self.selected != layer {
            self.select_layer(layer);
        }
        self.authoring.inline_effect_focus = false;
        let id = effect_key_id(layer, effect, property, time);
        if mods.command || mods.shift {
            if !self.authoring.selected_keys.remove(&id) {
                self.authoring.selected_keys.insert(id);
            }
        } else if !self.authoring.selected_keys.contains(&id) {
            self.authoring.selected_keys.clear();
            self.authoring.selected_keys.insert(id);
        }
        let snap = self.session.snapshot();
        self.authoring.effect_key_revision = Some((snap.session_id, snap.revision));
        self.authoring.graph_property = property.into();
        self.authoring.graph_target = TrackTarget::Effect(effect);
        self.authoring.key_context =
            Some((snap.session_id, snap.document.composition().id.clone()));
    }
    #[cfg(test)]
    pub(super) fn select_effect_property_keys(
        &mut self,
        layer: &str,
        effect: usize,
        property: &str,
        add: bool,
    ) {
        if !self.flush_fields() {
            return;
        }
        if self.selected != layer {
            self.select_layer(layer);
        }
        if !add {
            self.authoring.selected_keys.clear();
        }
        let snap = self.session.snapshot();
        if let Some(track) = snap
            .document
            .composition()
            .layers
            .iter()
            .find(|l| l.id == layer)
            .and_then(|l| l.effects.get(effect))
            .and_then(|e| e.animation.get(property))
        {
            for key in &track.keys {
                self.authoring
                    .selected_keys
                    .insert(effect_key_id(layer, effect, property, key.time));
            }
        }
        self.authoring.effect_key_revision = Some((snap.session_id, snap.revision));
        self.authoring.graph_property = property.into();
        self.authoring.graph_target = TrackTarget::Effect(effect);
        self.authoring.key_context =
            Some((snap.session_id, snap.document.composition().id.clone()));
    }
    pub(super) fn select_property_keys(&mut self, layer: &str, property: &str, add: bool) {
        if !self.flush_fields() {
            return;
        }
        if self.selected != layer {
            self.select_layer(layer);
        }
        self.authoring.inline_effect_focus = false;
        self.remember_graph_channel_row(layer,property,add);
        self.authoring.graph_target = TrackTarget::Layer;
        if !add {
            self.authoring.selected_keys.clear();
        }
        let doc = aetherflow_headless::modifiers::edit_document(&self.session.snapshot().document);
        if let Some(track) = doc
            .composition()
            .layers
            .iter()
            .find(|l| l.id == layer)
            .and_then(|l| l.tracks.iter().find(|t| t.property == property))
        {
            for key in &track.keys {
                self.authoring
                    .selected_keys
                    .insert(key_id(layer, property, key.time));
            }
        }
        self.authoring.key_context = Some((
            self.session.snapshot().session_id,
            doc.composition().id.clone(),
        ));
        self.authoring.graph_property = property.into();
    }
    pub(super) fn selected_key(&self, layer: &str, property: &str, time: Time) -> bool {
        self.authoring
            .selected_keys
            .contains(&key_id(layer, property, time))
    }
    pub(super) fn selected_effect_key(
        &self,
        layer: &str,
        effect: usize,
        property: &str,
        time: Time,
    ) -> bool {
        self.authoring
            .selected_keys
            .contains(&effect_key_id(layer, effect, property, time))
    }
    pub(super) fn shift_selected_keys(&mut self, frames: i64, value: Option<(&str, usize, f64)>) {
        self.reconcile_effect_key_targets();
        if !self.flush_fields() {
            return;
        }
        self.reconcile_effect_key_targets();
        let before = self.session.snapshot().document;
        match moved_keys(&before, &self.authoring.selected_keys, frames, value) {
            Ok((doc, selection)) => {
                self.apply(vec![Command::ReplaceDocument { document: doc }]);
                self.authoring.selected_keys = selection;
                let snap = self.session.snapshot();
                self.authoring.effect_key_revision = Some((snap.session_id, snap.revision));
            }
            Err(e) => self.status = e,
        }
    }
    pub(super) fn apply_moved_graph_keys(
        &mut self,
        frames: i64,
        value: Option<(&str, usize, f64)>,
        target: TrackTarget,
    ) {
        if !self.flush_fields() {
            return;
        }
        self.reconcile_effect_key_targets();
        let before = self.session.snapshot().document;
        let layer = self.selected.clone();
        match moved_graph_keys(
            &before,
            &self.authoring.selected_keys,
            frames,
            value,
            (&layer, target),
        ) {
            Ok((document, selection)) => {
                self.apply(vec![Command::ReplaceDocument { document }]);
                self.authoring.selected_keys = selection;
                let snap = self.session.snapshot();
                self.authoring.effect_key_revision = Some((snap.session_id, snap.revision));
            }
            Err(error) => self.status = error,
        }
    }
    pub(super) fn delete_selected_keys(&mut self) {
        self.reconcile_effect_key_targets();
        if !self.flush_fields() {
            return;
        }
        self.reconcile_effect_key_targets();
        let source = self.session.snapshot().document;
        let doc = aetherflow_headless::modifiers::edit_document(&source);
        let mut commands = Vec::new();
        let mut effect_document = source.clone();
        let mut effects_changed = false;
        for layer in &mut effect_document.composition_mut().layers {
            for (effect_index, effect) in layer.effects.iter_mut().enumerate() {
                let sample = aetherflow_headless::effects::animated(effect, self.time());
                let properties: Vec<_> = effect.animation.keys().cloned().collect();
                for property in properties {
                    let Some(track) = effect.animation.get_mut(&property) else {
                        continue;
                    };
                    let old_len = track.keys.len();
                    track.keys.retain(|key| {
                        !self.authoring.selected_keys.contains(&effect_key_id(
                            &layer.id,
                            effect_index,
                            &property,
                            key.time,
                        ))
                    });
                    if track.keys.len() == old_len {
                        continue;
                    }
                    effects_changed = true;
                    if track.keys.is_empty() {
                        effect.animation.remove(&property);
                        if property == "amount" {
                            effect.amount = sample.amount;
                        } else if let Some(value) = sample.params.get(&property) {
                            effect.params.insert(property.clone(), *value);
                        }
                    }
                }
            }
        }
        if effects_changed {
            commands.push(Command::ReplaceDocument {
                document: effect_document,
            });
        }
        for layer in &doc.composition().layers {
            for track in &layer.tracks {
                let mut next = track.clone();
                next.keys
                    .retain(|key| !self.selected_key(&layer.id, &track.property, key.time));
                if next.keys.len() == track.keys.len() {
                    continue;
                }
                if next.keys.is_empty() {
                    commands.push(Command::RemoveTrack {
                        layer: layer.id.clone(),
                        property: track.property.clone(),
                    });
                    if track.property!=aetherflow_headless::footage_time::PROPERTY{
                        commands.push(Command::Property {
                            layer: layer.id.clone(),
                            property: track.property.clone(),
                            value: evaluate::value(layer, &track.property, self.time()).unwrap(),
                        });
                    }
                } else {
                    commands.push(Command::Track {
                        layer: layer.id.clone(),
                        value: next,
                    });
                }
            }
        }
        if !commands.is_empty() {
            self.apply(commands);
            self.rebind_effect_key_revision();
        }
        self.authoring.selected_keys.clear();
    }
}
fn pasted_keys(
    doc: &Document,
    clip: &Clipboard,
    targets: &[String],
    at: Time,
) -> Result<(Document, BTreeSet<KeyId>), String> {
    if targets.is_empty() {
        return Err("Select destination layers before pasting keyframes".into());
    }
    if clip.layers.len() != 1 && clip.layers.len() != targets.len() {
        return Err("Select one destination for each copied layer".into());
    }
    let shift = evaluate::subtract_time(at, clip.start).map_err(|e| e.to_string())?;
    let view = aetherflow_headless::modifiers::edit_document(doc);
    let doc = &view;
    let mut next = doc.clone();
    let mut selection = BTreeSet::new();
    for (i, id) in targets.iter().enumerate() {
        let l = next
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| &l.id == id)
            .ok_or("A destination layer no longer exists")?;
        for copied in &clip.layers[if clip.layers.len() == 1 { 0 } else { i }].1 {
            if copied.property.starts_with("object") && !l.scene_3d && l.object_transform.is_none()
            {
                return Err("Paste 3D transform keys onto a 3D layer".into());
            }
            let mut tracks = vec![copied.clone()];
            if let Some(names) = aetherflow_headless::channels::names(&copied.property) {
                if l.tracks
                    .iter()
                    .any(|t| names.contains(&t.property.as_str()))
                {
                    if aetherflow_headless::channels::has_spatial(copied){return Err("Paste spatial Motion Path keys onto a combined Position track; separated axes cannot represent them".into());}
                    tracks = names
                        .iter()
                        .enumerate()
                        .map(|(axis, name)| {
                            let mut t = copied.clone();
                            t.property = (*name).into();
                            for k in &mut t.keys {
                                k.value = k.value[axis].clone();
                            }
                            t
                        })
                        .collect();
                }
            }
            for mut copied in tracks {
                if let Some((base, _)) = aetherflow_headless::channels::axis(&copied.property) {
                    aetherflow_headless::channels::split(l, base).map_err(|e|e.to_string())?;
                }
                for key in &mut copied.keys {
                    key.time = evaluate::add_time(key.time, shift).map_err(|e| e.to_string())?;
                    selection.insert(key_id(id, &copied.property, key.time));
                }
                if let Some(existing) = l.tracks.iter_mut().find(|t| t.property == copied.property)
                {
                    existing
                        .keys
                        .retain(|k| !copied.keys.iter().any(|p| p.time.compare(k.time).is_eq()));
                    existing.keys.extend(copied.keys);
                    existing.keys.sort_by(|a, b| a.time.compare(b.time));
                } else {
                    l.tracks.push(copied);
                }
            }
        }
    }
    let tracks: Vec<_> = next
        .compositions
        .iter()
        .flat_map(|c| c.layers.iter().flat_map(|l| &l.tracks))
        .collect();
    let flags = [
        (
            "eased-tracks.v1",
            tracks.iter().any(|t| t.interpolation != "linear"),
        ),
        (aetherflow_headless::footage_time::FEATURE,tracks.iter().any(|t|t.property==aetherflow_headless::footage_time::PROPERTY)),
        ("per-key-interpolation.v1", tracks.iter().any(|t| t.has_side_modes())),
        (aetherflow_headless::spatial_path::FEATURE,tracks.iter().any(|t|aetherflow_headless::spatial_path::has_spatial(t))),
        (aetherflow_headless::document::VALUE_OVERSHOOT_FEATURE, tracks.iter().any(|t| t.has_value_overshoot())),
        (
            "weighted-tangents.v1",
            tracks.iter().any(|t| {
                t.interpolation == "weighted" || t.keys.iter().any(|k| k.tangents.is_some())
            }),
        ),
        (
            "separate-dimensions.v1",
            tracks
                .iter()
                .any(|t| aetherflow_headless::channels::axis(&t.property).is_some()),
        ),
        (
            "animated-3d.v1",
            tracks.iter().any(|t| t.property.starts_with("object")),
        ),
        (
            "transform-2d.v1",
            tracks
                .iter()
                .any(|t| !["position", "opacity"].contains(&t.property.as_str())),
        ),
    ];
    for (feature, needed) in flags {
        if needed {
            editor::feature(&mut next, feature);
        }
    }
    aetherflow_headless::modifiers::finish_edit(&mut next).map_err(|e| e.to_string())?;
    next.validate()
        .map_err(|e| format!("Keyframes could not be pasted: {e}"))?;
    Ok((next, selection))
}
fn pasted_effect_keys(
    doc: &Document,
    clip: &EffectKeyClipboard,
    layer_id: &str,
    effect_index: usize,
    destination_property: &str,
    at: Time,
) -> Result<(Document, BTreeSet<KeyId>), String> {
    if clip.tracks.is_empty() {
        return Err("The effect-key clipboard is empty".into());
    }
    if clip.tracks.len() == 1 && clip.tracks[0].property != destination_property {
        return Err("Select the matching effect parameter row before pasting".into());
    }
    let view = aetherflow_headless::modifiers::edit_document(doc);
    let mut next = view.clone();
    let duration = next.composition().duration;
    let layer = next
        .composition_mut()
        .layers
        .iter_mut()
        .find(|layer| layer.id == layer_id)
        .ok_or("Select a destination layer before pasting effect keyframes")?;
    let effect = layer
        .effects
        .get_mut(effect_index)
        .ok_or("The selected effect target is stale")?;
    if effect.kind != clip.kind {
        return Err("Paste effect keys onto the matching effect type".into());
    }
    let destination_plugin =
        aetherflow_headless::plugin_api::external_effect_manifest(&effect.kind)
            .map(|manifest| manifest.id);
    if destination_plugin != clip.plugin_id
        || (clip.plugin_id.is_some() && destination_plugin.is_none())
    {
        return Err("The source effect plugin is unavailable or does not match".into());
    }
    let shift = at;
    let mut selection = BTreeSet::new();
    for copied in &clip.tracks {
        if effect.animation.len() >= 64 && !effect.animation.contains_key(&copied.property) {
            return Err("The destination effect supports at most 64 animated parameters".into());
        }
        let mut track = copied.clone();
        for key in &mut track.keys {
            key.time = evaluate::add_time(key.time, shift).map_err(|error| error.to_string())?;
            if key.time.num < 0 || key.time.compare(duration).is_gt() {
                return Err("Pasted effect keys must stay within the composition".into());
            }
            selection.insert(effect_key_id(
                layer_id,
                effect_index,
                &track.property,
                key.time,
            ));
        }
        track.keys.sort_by(|a, b| a.time.compare(b.time));
        if let Some(existing) = effect.animation.get_mut(&track.property) {
            existing.interpolation = track.interpolation;
            existing.keys.retain(|key| {
                !track
                    .keys
                    .iter()
                    .any(|pasted| key.time.compare(pasted.time).is_eq())
            });
            existing.keys.extend(track.keys);
            existing.keys.sort_by(|a, b| a.time.compare(b.time));
        } else {
            effect.animation.insert(track.property.clone(), track);
        }
    }
    if !aetherflow_headless::effects::valid_animation(effect) {
        return Err("The copied keys are not supported by the destination effect".into());
    }
    if clip.tracks.iter().any(|t| t.has_side_modes()) {
        editor::feature(&mut next, "per-key-interpolation.v1");
        editor::feature(&mut next, "weighted-tangents.v1");
    }
    aetherflow_headless::modifiers::finish_edit(&mut next).map_err(|error| error.to_string())?;
    next.validate()
        .map_err(|error| format!("Effect keyframes could not be pasted: {error}"))?;
    Ok((next, selection))
}
pub fn moved_keys(
    doc: &Document,
    selected: &BTreeSet<KeyId>,
    delta: i64,
    value: Option<(&str, usize, f64)>,
) -> Result<(Document, BTreeSet<KeyId>), String> {
    moved_keys_target(doc, selected, delta, value, TrackTarget::Layer)
}
pub fn moved_keys_target(
    doc: &Document,
    selected: &BTreeSet<KeyId>,
    delta: i64,
    value: Option<(&str, usize, f64)>,
    value_target: TrackTarget,
) -> Result<(Document, BTreeSet<KeyId>), String> {
    moved_keys_internal(doc, selected, delta, value, Some(value_target), None,None)
}
pub fn moved_graph_keys(
    doc: &Document,
    selected: &BTreeSet<KeyId>,
    delta: i64,
    value: Option<(&str, usize, f64)>,
    value_target: (&str, TrackTarget),
) -> Result<(Document, BTreeSet<KeyId>), String> {
    moved_keys_internal(
        doc,
        selected,
        delta,
        value,
        Some(value_target.1),
        Some(value_target.0),None,
    )
}
pub(super) fn moved_graph_keys_group(doc:&Document,selected:&BTreeSet<KeyId>,delta:i64,values:&std::collections::BTreeMap<String,(usize,f64)>,layer:&str)->Result<(Document,BTreeSet<KeyId>),String>{
    moved_keys_internal(doc,selected,delta,None,Some(TrackTarget::Layer),Some(layer),Some(values))
}
fn moved_keys_internal(
    doc: &Document,
    selected: &BTreeSet<KeyId>,
    delta: i64,
    value: Option<(&str, usize, f64)>,
    value_target: Option<TrackTarget>,
    value_layer: Option<&str>,
    group_values:Option<&std::collections::BTreeMap<String,(usize,f64)>>,
) -> Result<(Document, BTreeSet<KeyId>), String> {
    let view = aetherflow_headless::modifiers::edit_document(doc);
    let doc = &view;
    let mut next = doc.clone();
    let fps = doc.composition().fps;
    let end_frame = doc.composition().duration.seconds() * fps.seconds();
    let times: Vec<_> = doc
        .composition()
        .layers
        .iter()
        .flat_map(|layer| {
            selected
                .iter()
                .filter(move |id| id.layer == layer.id)
                .filter_map(move |id| {
                    let track = match id.target {
                        TrackTarget::Layer => layer
                            .tracks
                            .iter()
                            .find(|track| track.property == id.property),
                        TrackTarget::Effect(index) => layer
                            .effects
                            .get(index)
                            .and_then(|effect| effect.animation.get(&id.property)),
                    }?;
                    track
                        .keys
                        .iter()
                        .find(|key| key.time.num == id.time_num && key.time.den == id.time_den)
                        .map(|key| key.time.seconds() * fps.seconds())
                })
        })
        .collect();
    if times.is_empty() {
        return Err("Select keyframes first".into());
    }
    let minimum = times.iter().copied().fold(f64::INFINITY, f64::min);
    let maximum = times.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let delta = delta.clamp(
        (-minimum).ceil().min(0.) as i64,
        (end_frame - maximum).floor().max(0.) as i64,
    );
    let shift = Time::new(delta * fps.den, fps.num).map_err(|e| e.to_string())?;
    let mut selection = BTreeSet::new();
    for layer in &mut next.composition_mut().layers {
        move_tracks(
            &layer.id,
            TrackTarget::Layer,
            layer.tracks.iter_mut(),
            selected,
            shift,
            value,
            value_target.as_ref(),
            value_layer,group_values,
            &mut selection,
        )?;
        for (index, effect) in layer.effects.iter_mut().enumerate() {
            move_tracks(
                &layer.id,
                TrackTarget::Effect(index),
                effect.animation.values_mut(),
                selected,
                shift,
                value,
                value_target.as_ref(),
                value_layer,group_values,
                &mut selection,
            )?;
        }
    }
    aetherflow_headless::modifiers::finish_edit(&mut next).map_err(|e| e.to_string())?;
    next.validate().map_err(|e| e.to_string())?;
    Ok((next, selection))
}
#[allow(clippy::too_many_arguments)]
fn move_tracks<'a>(
    layer_id: &str,
    target: TrackTarget,
    tracks: impl Iterator<Item = &'a mut aetherflow_headless::document::Track>,
    selected: &BTreeSet<KeyId>,
    shift: Time,
    value: Option<(&str, usize, f64)>,
    value_target: Option<&TrackTarget>,
    value_layer: Option<&str>,
    group_values:Option<&std::collections::BTreeMap<String,(usize,f64)>>,
    selection: &mut BTreeSet<KeyId>,
) -> Result<(), String> {
    for track in tracks {
        for key in &mut track.keys {
            let id = KeyId {
                layer: layer_id.into(),
                target: target.clone(),
                property: track.property.clone(),
                time_num: key.time.num,
                time_den: key.time.den,
            };
            if !selected.contains(&id) {
                continue;
            }
            key.time = evaluate::add_time(key.time, shift).map_err(|e| e.to_string())?;
            let change=if value_target==Some(&target)&&value_layer.is_none_or(|layer|layer==layer_id){
                group_values.and_then(|v|v.get(&track.property).copied()).or_else(||value.filter(|(property,_,_)|*property==track.property).map(|(_,axis,amount)|(axis,amount)))
            }else{None};
            if let Some((axis,amount))=change{
                if let Some(v)=key.value.as_f64(){key.value=serde_json::json!(v+amount);}
                else if let Some(v)=key.value.get(axis).and_then(|v|v.as_f64()){key.value[axis]=serde_json::json!(v+amount);}
            }
            selection.insert(target_key_id(
                layer_id,
                target.clone(),
                &track.property,
                key.time,
            ));
        }
        track.keys.sort_by(|a, b| a.time.compare(b.time));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn effect_scene() -> Document {
        let mut doc = editor::blank();
        let layer = &mut doc.composition_mut().layers[0];
        let mut first = aetherflow_headless::effects::default_effect("glow");
        let mut second = first.clone();
        for (effect, low, high, param_low, param_high) in [
            (&mut first, 1.0, 3.0, 0.2, 0.8),
            (&mut second, 2.0, 4.0, 0.3, 0.9),
        ] {
            effect.animation.insert(
                "amount".into(),
                aetherflow_headless::document::Track {
                    property: "amount".into(),
                    interpolation: "linear".into(),
                    keys: vec![
                        aetherflow_headless::document::Key {
                            time: Time::new(0, 1).unwrap(),
                            value: serde_json::json!(low),
                            tangents: None,
                        },
                        aetherflow_headless::document::Key {
                            time: Time::new(2, 1).unwrap(),
                            value: serde_json::json!(high),
                            tangents: None,
                        },
                    ],
                },
            );
            effect.animation.insert(
                "threshold".into(),
                aetherflow_headless::document::Track {
                    property: "threshold".into(),
                    interpolation: "linear".into(),
                    keys: vec![
                        aetherflow_headless::document::Key {
                            time: Time::new(0, 1).unwrap(),
                            value: serde_json::json!(param_low),
                            tangents: None,
                        },
                        aetherflow_headless::document::Key {
                            time: Time::new(2, 1).unwrap(),
                            value: serde_json::json!(param_high),
                            tangents: None,
                        },
                    ],
                },
            );
        }
        layer.effects = vec![first, second];
        layer.tracks.push(aetherflow_headless::document::Track {
            property: "opacity".into(),
            interpolation: "linear".into(),
            keys: vec![
                aetherflow_headless::document::Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.2),
                    tangents: None,
                },
                aetherflow_headless::document::Key {
                    time: Time::new(2, 1).unwrap(),
                    value: serde_json::json!(0.8),
                    tangents: None,
                },
            ],
        });
        editor::feature(&mut doc, "color-effects.v1");
        editor::feature(&mut doc, "image-effects.v1");
        doc
    }
    fn scene() -> Document {
        let mut doc = editor::blank();
        let layer = &mut doc.composition_mut().layers[0];
        layer.tracks = vec![aetherflow_headless::document::Track {
            property: "opacity".into(),
            interpolation: "linear".into(),
            keys: vec![
                aetherflow_headless::document::Key {
                    tangents: None,
                    time: Time::new(1, 2).unwrap(),
                    value: serde_json::json!(0.2),
                },
                aetherflow_headless::document::Key {
                    tangents: None,
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(0.6),
                },
            ],
        }];
        doc
    }
    #[test]
    fn property_selection_and_group_delete_are_undoable() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.session = Session::new(scene()).unwrap();
        let layer = s.session.snapshot().document.composition().layers[0]
            .id
            .clone();
        s.selected = layer.clone();
        s.sync_fields();
        s.select_property_keys(&layer, "opacity", false);
        assert_eq!(s.authoring.selected_keys.len(), 2);
        let before = s.session.snapshot().document;
        s.delete_selected_keys();
        assert!(s.layer().unwrap().tracks.is_empty());
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn group_time_and_value_edit_preserves_spacing_and_undo() {
        let doc = scene();
        let layer = &doc.composition().layers[0];
        let ids = layer.tracks[0]
            .keys
            .iter()
            .map(|k| key_id(&layer.id, "opacity", k.time))
            .collect();
        let (next, selected) = moved_keys(&doc, &ids, 3, Some(("opacity", 0, 0.1))).unwrap();
        let keys = &next.composition().layers[0].tracks[0].keys;
        assert!((keys[1].time.seconds() - keys[0].time.seconds() - 0.5).abs() < 1e-9);
        assert!((keys[0].value.as_f64().unwrap() - 0.3).abs() < 1e-9);
        assert_eq!(selected.len(), 2);
        let mut session = Session::new(doc.clone()).unwrap();
        session
            .apply(
                session.revision(),
                &[Command::ReplaceDocument { document: next }],
            )
            .unwrap();
        session.undo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, doc);
    }
    #[test]
    fn key_collisions_and_invalid_group_values_refuse_atomically() {
        let doc = scene();
        let layer = &doc.composition().layers[0];
        let ids = BTreeSet::from([key_id(&layer.id, "opacity", layer.tracks[0].keys[0].time)]);
        let half = (doc.composition().fps.seconds() / 2.) as i64;
        assert!(moved_keys(&doc, &ids, half, None).is_err());
        assert!(moved_keys(&doc, &ids, 0, Some(("opacity", 0, 2.))).is_err());
    }
    fn studio() -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut d = scene();
        editor::materialize_sources(&mut d).unwrap();
        s.selected = d.composition().layers[0].id.clone();
        s.session = Session::new(d).unwrap();
        s.ux.hover_panel = "Timeline".into();
        s.sync_fields();
        s
    }
    #[test]
    fn selected_key_easy_ease_keeps_other_keys_and_pastes_and_undoes() {
        use aetherflow_headless::document::TemporalMode;
        let mut s = studio();
        let id = s.selected.clone();
        let before = s.session.snapshot().document;
        let first = before.composition().layers[0].tracks[0].keys[0].time;
        let ctx = egui::Context::default();
        // Initialize native panel-selection context before authoring keys.
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| s.app_shortcuts(&ctx));
        out.textures_delta.clear();
        s.select_key(&id, "opacity", first, egui::Modifiers::NONE);
        s.ux.hover_panel = "Timeline".into();
        let selection = s.authoring.selected_keys.clone();
        let modifiers = egui::Modifiers { command: true, shift: true, ..Default::default() };
        let mut out = ctx.run_ui(egui::RawInput {
            events: [true, false].into_iter().map(|pressed| egui::Event::Key {
                key: egui::Key::F9, physical_key: None, pressed, repeat: false, modifiers,
            }).collect(),
            ..Default::default()
        }, |_| s.app_shortcuts(&ctx));
        out.textures_delta.clear();
        let after = s.session.snapshot().document;
        let track = &after.composition().layers[0].tracks[0];
        let prev = &before.composition().layers[0].tracks[0];
        assert_eq!(track.interpolation, prev.interpolation);
        assert_eq!(track.keys[0].time, prev.keys[0].time);
        assert_eq!(track.keys[0].value, prev.keys[0].value);
        assert_eq!(track.keys[0].tangents.unwrap().outgoing_mode, Some(TemporalMode::Bezier));
        assert_eq!(track.keys[0].tangents.unwrap().incoming_mode, None);
        assert_eq!(track.keys[1], prev.keys[1]);
        assert_eq!(s.authoring.selected_keys, selection);
        assert_eq!(Document::parse(&serde_json::to_vec(&after).unwrap()).unwrap(), after);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, before);
        s.session.redo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, after);
        s.select_key(&id, "opacity", first, egui::Modifiers::NONE);
        assert!(s.copy_keyframes());
        s.frame = 36;
        s.paste_keyframes();
        let pasted = s.layer().unwrap().tracks[0].keys.iter().find(|k| k.time.seconds() == 1.5).unwrap().clone();
        assert_eq!(pasted.tangents, track.keys[0].tangents);
        assert_eq!(pasted.value, track.keys[0].value);
    }

    #[test]
    fn individual_key_modes_are_independent_and_discrete_effects_refuse() {
        use aetherflow_headless::document::{Key, TemporalMode, Track};
        let doc = scene();
        let layer = &doc.composition().layers[0];
        let selected = BTreeSet::from([key_id(&layer.id, "opacity", layer.tracks[0].keys[0].time)]);
        let both = eased_keys(&doc, &selected, KeyEaseAction::EasyEase).unwrap();
        let handles = both.composition().layers[0].tracks[0].keys[0].tangents.unwrap();
        assert_eq!((handles.incoming_mode, handles.outgoing_mode), (Some(TemporalMode::Bezier),Some(TemporalMode::Bezier)));
        let linear = eased_keys(&both, &selected, KeyEaseAction::Linear).unwrap();
        let handles = linear.composition().layers[0].tracks[0].keys[0].tangents.unwrap();
        assert_eq!((handles.incoming_mode, handles.outgoing_mode), (Some(TemporalMode::Linear),Some(TemporalMode::Linear)));
        let incoming = eased_keys(&linear, &selected, KeyEaseAction::EaseIn).unwrap();
        let handles = incoming.composition().layers[0].tracks[0].keys[0].tangents.unwrap();
        assert_eq!((handles.incoming_mode, handles.outgoing_mode), (Some(TemporalMode::Bezier),Some(TemporalMode::Linear)));
        let inherited = eased_keys(&incoming, &selected, KeyEaseAction::Inherit).unwrap();
        assert!(!inherited.composition().layers[0].tracks[0].has_side_modes());

        let mut discrete = doc.clone();
        let mut effect = aetherflow_headless::effects::default_effect("studio.aetherflow.hue-saturation");
        effect.animation.insert("colorize".into(), Track {
            property: "colorize".into(), interpolation: "hold".into(),
            keys: vec![Key { time: Time::new(0,1).unwrap(), value: serde_json::json!(0.), tangents: None }],
        });
        discrete.composition_mut().layers[0].effects.push(effect);
        let selected = BTreeSet::from([effect_key_id(&layer.id, 0, "colorize", Time::new(0,1).unwrap())]);
        assert!(eased_keys(&discrete, &selected, KeyEaseAction::EasyEase).is_err());
    }
    #[test]
    fn stale_selection_rejects_all_ease_changes_and_effect_copies_remain_isolated() {
        use aetherflow_headless::document::TemporalMode;
        let doc = effect_scene();
        let layer = &doc.composition().layers[0];
        let first = layer.effects[0].animation["amount"].keys[0].time;
        let good = effect_key_id(&layer.id, 0, "amount", first);
        let bad = effect_key_id(&layer.id, 20, "amount", first);
        assert!(eased_keys(&doc, &BTreeSet::from([good.clone(), bad]), KeyEaseAction::EasyEase).is_err());
        let after = eased_keys(&doc, &BTreeSet::from([good]), KeyEaseAction::Hold).unwrap();
        let edited = &after.composition().layers[0];
        assert_eq!(edited.effects[0].animation["amount"].keys[0].tangents.unwrap().outgoing_mode, Some(TemporalMode::Hold));
        assert_eq!(edited.effects[1], layer.effects[1]);
        assert_eq!(edited.tracks, layer.tracks);
        assert_eq!(edited.effects[0].animation["amount"].keys[1],layer.effects[0].animation["amount"].keys[1]);
    }
    #[test]
    fn native_key_copy_paste_replaces_collision_not_layer_and_undoes() {
        let mut s = studio();
        let id = s.selected.clone();
        let before = s.session.snapshot().document;
        s.select_key(&id, "opacity", Time::new(1, 2).unwrap(), Default::default());
        s.dispatch("copy", &egui::Context::default());
        s.frame = 24;
        s.dispatch("paste", &egui::Context::default());
        assert_eq!(s.session.snapshot().document.composition().layers.len(), 1);
        let l = s.layer().unwrap();
        assert_eq!(l.tracks[0].keys.len(), 2);
        assert_eq!(l.tracks[0].keys[1].value, serde_json::json!(0.2));
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn group_clipboard_preserves_spacing_values_handles_and_selection() {
        let mut s = studio();
        let mut d = s.session.snapshot().document;
        let t = &mut d.composition_mut().layers[0].tracks[0];
        t.interpolation = "weighted".into();
        t.keys[0].tangents = Some(aetherflow_headless::document::TemporalTangents {
            outgoing: [0.6, 0.2],
            ..Default::default()
        });
        editor::feature(&mut d, "eased-tracks.v1");
        editor::feature(&mut d, "weighted-tangents.v1");
        s.replace_project(d);
        let id = s.selected.clone();
        s.select_property_keys(&id, "opacity", false);
        let before = s.session.snapshot().document;
        s.copy_authoring_selection();
        s.frame = 36;
        s.paste_authoring_selection();
        let l = s.layer().unwrap();
        let keys = &l.tracks[0].keys;
        assert_eq!(keys.len(), 4);
        assert_eq!(keys[2].time, Time::new(3, 2).unwrap());
        assert_eq!(keys[3].time, Time::new(2, 1).unwrap());
        assert_eq!(keys[2].value, keys[0].value);
        assert_eq!(keys[2].tangents, keys[0].tangents);
        assert_eq!(s.authoring.selected_keys.len(), 2);
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn paste_to_another_layer_and_out_of_range_failure_are_atomic() {
        let mut s = studio();
        let id = s.selected.clone();
        s.select_property_keys(&id, "opacity", false);
        s.copy_authoring_selection();
        s.add();
        let dest = s.selected.clone();
        s.frame = 12;
        s.paste_authoring_selection();
        assert_ne!(dest, id);
        assert_eq!(s.layer().unwrap().tracks[0].keys.len(), 2);
        let before = s.session.snapshot().document;
        s.frame = 95;
        s.paste_authoring_selection();
        assert_eq!(s.session.snapshot().document, before);
        assert!(s.status.contains("could not be pasted"));
    }
    #[test]
    fn modifier_keys_use_timeline_graph_clipboard_delete_and_history() {
        for graph in [false, true] {
            let mut s = studio();
            let mut doc = s.session.snapshot().document;
            let l = &mut doc.composition_mut().layers[0];
            let mut m = aetherflow_headless::modifiers::Modifier::new("transform", "motion".into());
            m.tracks = std::mem::take(&mut l.tracks);
            m.tracks[0].property = "x".into();
            l.modifiers.push(m);
            editor::feature(&mut doc, "layer-modifiers.v1");
            s.session = Session::new(doc.clone()).unwrap();
            let property = aetherflow_headless::modifiers::channel("motion", "x");
            s.expanded_layers.insert(s.selected.clone());
            s.ux.property_filter = property.clone();
            s.authoring.graph = graph;
            s.authoring.graph_property = property.clone();
            let ctx = egui::Context::default();
            gesture_frame(&mut s, &ctx, vec![]);
            let points = gesture_frame(&mut s, &ctx, vec![]);
            assert_eq!(
                points.len(),
                2,
                "modifier diamonds/graph keys missing: graph={graph}"
            );
            let bounds = Rect::from_two_pos(points[0], points[1]).expand(8.);
            gesture_frame(
                &mut s,
                &ctx,
                vec![
                    egui::Event::PointerMoved(bounds.min),
                    pointer(bounds.min, true),
                ],
            );
            gesture_frame(&mut s, &ctx, vec![egui::Event::PointerMoved(bounds.max)]);
            gesture_frame(&mut s, &ctx, vec![pointer(bounds.max, false)]);
            assert_eq!(s.authoring.selected_keys.len(), 2);
            s.copy_keyframes();
            s.frame = 36;
            s.paste_keyframes();
            assert_eq!(s.layer().unwrap().modifiers[0].tracks[0].keys.len(), 4);
            s.shift_selected_keys(2, Some((&property, 0, 5.)));
            assert_eq!(
                s.layer().unwrap().modifiers[0].tracks[0].keys[2].value,
                serde_json::json!(5.2)
            );
            s.delete_selected_keys();
            assert_eq!(s.layer().unwrap().modifiers[0].tracks[0].keys.len(), 2);
            s.session.undo(s.session.revision()).unwrap();
            assert_eq!(s.layer().unwrap().modifiers[0].tracks[0].keys.len(), 4);
            let command = editor::interpolation(
                &s.session.snapshot().document,
                &s.selected,
                &property,
                "weighted",
            )
            .unwrap();
            s.apply(vec![command]);
            assert_eq!(
                s.layer().unwrap().modifiers[0].tracks[0].interpolation,
                "weighted"
            );
            let saved = s.session.snapshot().document;
            assert_eq!(
                Document::parse(&serde_json::to_vec(&saved).unwrap()).unwrap(),
                saved
            );
            assert!(saved.composition().layers[0].tracks.is_empty());
            // The same shared toggle removes and restores the modifier key without touching a layer.
            let l = s.layer().unwrap();
            let at = l.modifiers[0].tracks[0].keys[0].time;
            s.apply(editor::toggle_key(&l, &property, at).unwrap());
            assert_eq!(s.layer().unwrap().modifiers[0].tracks[0].keys.len(), 3);
        }
    }
    fn gesture_frame(
        s: &mut Studio,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> Vec<egui::Pos2> {
        let mut events = events;
        events.insert(
            0,
            egui::Event::ModifiersChanged(egui::Modifiers {
                shift: true,
                ..Default::default()
            }),
        );
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100., 650.),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                let doc = s.session.snapshot().document;
                s.timeline_panel(ui, ctx, &doc);
            },
        );
        let mut points = Vec::new();
        for shape in &out.shapes {
            match &shape.shape {
                egui::Shape::Path(p)
                    if !s.authoring.graph
                        && p.points.len() == 4
                        && p.points
                            .iter()
                            .all(|p| s.ux.timeline_ruler.is_some_and(|r| p.x >= r.left())) =>
                {
                    points.push(
                        p.points
                            .iter()
                            .fold(egui::Pos2::ZERO, |a, p| a + p.to_vec2() / 4.),
                    );
                }
                egui::Shape::Circle(c)
                    if s.authoring.graph
                        && (c.radius - 4.).abs() < 0.01
                        && s.authoring.graph_plot.is_some_and(|r| r.contains(c.center)) =>
                {
                    points.push(c.center)
                }
                _ => (),
            }
        }
        out.textures_delta.clear();
        points
    }
    fn pointer(p: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers {
                shift: true,
                ..Default::default()
            },
        }
    }
    #[test]
    fn shift_marquee_selects_visible_keys_in_timeline_and_graph_without_scrubbing() {
        for graph in [false, true] {
            let mut s = studio();
            s.expanded_layers.insert(s.selected.clone());
            s.ux.property_filter = "opacity".into();
            s.authoring.graph = graph;
            s.authoring.graph_property = "opacity".into();
            s.frame = 7;
            let before = s.session.snapshot().document;
            let ctx = egui::Context::default();
            gesture_frame(&mut s, &ctx, vec![]);
            let points = gesture_frame(&mut s, &ctx, vec![]);
            assert_eq!(points.len(), 2, "graph={graph}: {points:?}");
            let bounds = Rect::from_two_pos(points[0], points[1]).expand(8.);
            let a = bounds.min;
            let b = bounds.max;
            gesture_frame(
                &mut s,
                &ctx,
                vec![egui::Event::PointerMoved(a), pointer(a, true)],
            );
            gesture_frame(&mut s, &ctx, vec![egui::Event::PointerMoved(b)]);
            gesture_frame(&mut s, &ctx, vec![pointer(b, false)]);
            assert_eq!(s.authoring.selected_keys.len(), 2, "graph={graph}");
            assert_eq!(s.frame, 7, "marquee must not scrub");
            assert_eq!(s.session.snapshot().document, before);
            s.copy_authoring_selection();
            s.frame = 36;
            s.paste_authoring_selection();
            assert_eq!(s.layer().unwrap().tracks[0].keys.len(), 4);
        }
    }
    #[test]
    fn subtract_marquee_and_empty_click_deselect_keys_without_losing_clipboard() {
        for graph in [false, true] {
            let mut s = studio();
            let layer = s.selected.clone();
            s.expanded_layers.insert(layer.clone());
            s.ux.property_filter = "opacity".into();
            s.authoring.graph = graph;
            s.authoring.graph_property = "opacity".into();
            s.frame = 7;
            s.select_property_keys(&layer, "opacity", false);
            s.copy_authoring_selection();
            let before = s.session.snapshot().document;
            let ctx = egui::Context::default();
            gesture_frame(&mut s, &ctx, vec![]);
            let points = gesture_frame(&mut s, &ctx, vec![]);
            assert_eq!(points.len(), 2);
            let a = points[0] - egui::vec2(8., 8.);
            let b = points[0] + egui::vec2(8., 8.);
            let subtract = egui::Event::ModifiersChanged(egui::Modifiers {
                ctrl: true,
                shift: true,
                ..Default::default()
            });
            gesture_frame(
                &mut s,
                &ctx,
                vec![
                    subtract.clone(),
                    egui::Event::PointerMoved(a),
                    pointer(a, true),
                ],
            );
            gesture_frame(
                &mut s,
                &ctx,
                vec![subtract.clone(), egui::Event::PointerMoved(b)],
            );
            gesture_frame(&mut s, &ctx, vec![subtract, pointer(b, false)]);
            assert_eq!(s.authoring.selected_keys.len(), 1, "graph={graph}");
            assert_eq!(s.frame, 7);
            assert_eq!(s.selected, layer);
            assert_eq!(s.session.snapshot().document, before);
            let empty = points[1] + egui::vec2(40., 0.);
            gesture_frame(
                &mut s,
                &ctx,
                vec![
                    egui::Event::ModifiersChanged(Default::default()),
                    egui::Event::PointerMoved(empty),
                    pointer(empty, true),
                ],
            );
            gesture_frame(
                &mut s,
                &ctx,
                vec![
                    egui::Event::ModifiersChanged(Default::default()),
                    pointer(empty, false),
                ],
            );
            assert!(s.authoring.selected_keys.is_empty(), "graph={graph}");
            assert_eq!(s.selected, layer);
            assert_eq!(s.session.snapshot().document, before);
            s.frame = 36;
            s.paste_authoring_selection();
            assert_eq!(
                s.layer().unwrap().tracks[0].keys.len(),
                4,
                "deselect must preserve copied keys"
            );
        }
    }
    #[test]
    fn duplicate_effect_targets_are_isolated_and_graph_value_delta_is_layer_scoped() {
        let mut doc = effect_scene();
        let original_layer = doc.composition().layers[0].clone();
        let mut other_layer = original_layer.clone();
        other_layer.id = "other-layer".into();
        other_layer.effects[1]
            .animation
            .get_mut("amount")
            .unwrap()
            .keys[0]
            .value = serde_json::json!(3.0);
        let composition = doc.composition_mut();
        composition.layers.push(other_layer);
        composition.layer_order.push("other-layer".into());
        let mut selected = BTreeSet::new();
        for layer in [&original_layer, &composition.layers[1]] {
            for key in &layer.effects[1].animation["amount"].keys {
                selected.insert(effect_key_id(&layer.id, 1, "amount", key.time));
            }
        }
        let (moved, selection) = moved_graph_keys(
            &doc,
            &selected,
            1,
            Some(("amount", 0, 0.5)),
            (&original_layer.id, TrackTarget::Effect(1)),
        )
        .unwrap();
        assert_eq!(selection.len(), 4);
        let first = &moved.composition().layers[0].effects;
        let other = &moved.composition().layers[1].effects;
        assert_eq!(
            first[0].animation["amount"].keys[0].value,
            serde_json::json!(1.0)
        );
        assert_eq!(
            first[1].animation["amount"].keys[0].value,
            serde_json::json!(2.5)
        );
        assert_eq!(
            other[1].animation["amount"].keys[0].value,
            serde_json::json!(3.0)
        );
        assert_eq!(
            first[1].animation["amount"].keys[0].time,
            Time::new(1, 24).unwrap()
        );
        assert_eq!(
            other[1].animation["amount"].keys[0].time,
            Time::new(1, 24).unwrap()
        );
        assert!(first[0].animation["amount"]
            .keys
            .iter()
            .all(|key| key.time.den != 24));
    }
    #[test]
    fn mixed_layer_and_effect_delete_samples_final_bases_and_undoes_once() {
        let mut s = studio();
        let doc = effect_scene();
        let id = doc.composition().layers[0].id.clone();
        s.session = Session::new(doc.clone()).unwrap();
        s.selected = id.clone();
        s.frame = 24;
        s.sync_fields();
        s.select_property_keys(&id, "opacity", false);
        s.select_effect_property_keys(&id, 0, "amount", true);
        s.select_effect_property_keys(&id, 0, "threshold", true);
        assert_eq!(s.authoring.selected_keys.len(), 6);
        s.authoring.graph_target = TrackTarget::Effect(0);
        s.authoring.effect_key_revision =
            Some((s.session.snapshot().session_id, s.session.revision()));
        s.delete_selected_keys();
        let after = s.session.snapshot().document;
        let layer = &after.composition().layers[0];
        assert!(layer.tracks.is_empty());
        assert_eq!(layer.opacity, 0.5);
        assert!(!layer.effects[0].animation.contains_key("amount"));
        assert!(!layer.effects[0].animation.contains_key("threshold"));
        assert!((layer.effects[0].amount - 2.0).abs() < 1e-9);
        assert!((layer.effects[0].params["threshold"] - 0.5).abs() < 1e-9);
        assert_eq!(s.authoring.graph_target, TrackTarget::Effect(0));
        let reopened = Document::parse(&after.serialize().unwrap()).unwrap();
        assert_eq!(
            reopened, after,
            "sampled base values must survive save and reopen"
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(s.session.snapshot().document, doc);
    }
    #[test]
    fn effect_keys_participate_in_j_k_timeline_navigation() {
        let mut s = studio();
        let doc = effect_scene();
        s.session = Session::new(doc).unwrap();
        s.frame = 0;
        s.timeline_command("time_key_next");
        assert_eq!(s.frame, 48);
        s.timeline_command("time_key_previous");
        assert_eq!(s.frame, 0);
    }
    #[test]
    fn stale_effect_index_is_cleared_before_delete_and_paste_is_refused() {
        let mut s = studio();
        let doc = effect_scene();
        let id = doc.composition().layers[0].id.clone();
        s.session = Session::new(doc.clone()).unwrap();
        s.selected = id.clone();
        s.select_effect_key(
            &id,
            1,
            "amount",
            Time::new(0, 1).unwrap(),
            Default::default(),
        );
        s.copy_keyframes();
        assert!(s
            .authoring
            .key_clipboard
            .as_ref()
            .is_some_and(|clip| clip.effect.is_some()));
        let before_unselected_paste = s.session.snapshot().document;
        s.authoring.effect_key_revision = None;
        s.paste_keyframes();
        assert_eq!(s.session.snapshot().document, before_unselected_paste);
        assert!(s.status.contains("current effect parameter row"));
        let mut reordered = s.session.snapshot().document;
        reordered.composition_mut().layers[0].effects.swap(0, 1);
        s.replace_project(reordered);
        let reordered_snapshot = s.session.snapshot().document;
        s.paste_keyframes();
        assert_eq!(s.session.snapshot().document, reordered_snapshot);
        assert!(s.status.contains("current effect parameter row"));
        s.delete_selected_keys();
        assert!(s.authoring.selected_keys.is_empty());
        assert_eq!(s.authoring.graph_target, TrackTarget::Layer);
        assert_eq!(
            s.session.snapshot().document.composition().layers[0].effects[0].animation["amount"]
                .keys
                .len(),
            2
        );
        assert_eq!(
            s.session.snapshot().document.composition().layers[0].effects[1].animation["amount"]
                .keys
                .len(),
            2
        );
    }

    #[test]
    fn effect_clipboard_cut_source_removal_paste_undo_redo_and_persistence() {
        let mut s = studio();
        let layer = s.selected.clone();
        let original = effect_scene();
        s.session = Session::new(original.clone()).unwrap();
        s.selected = layer.clone();
        s.frame = 24;
        s.sync_fields();
        s.select_effect_property_keys(&layer, 0, "amount", false);
        s.cut_selected_keyframes();
        let after_cut = s.session.snapshot().document;
        assert!(!after_cut.composition().layers[0].tracks.is_empty());
        assert!(!after_cut.composition().layers[0].effects[0]
            .animation
            .contains_key("amount"));
        assert_eq!(s.authoring.selected_keys.len(), 0);
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(
            s.session.snapshot().document,
            original,
            "Cut is one undo step"
        );
        s.session.redo(s.session.revision()).unwrap();
        assert!(
            !s.session.snapshot().document.composition().layers[0].effects[0]
                .animation
                .contains_key("amount")
        );

        // Remove the cut source instance after the clipboard has captured all key data.
        let mut without_source = s.session.snapshot().document;
        without_source.composition_mut().layers[0].effects.remove(0);
        s.replace_project(without_source);
        s.select_effect_property_keys(&layer, 0, "amount", false);
        s.frame = 24;
        let pre_paste_layer_tracks = s.layer().unwrap().tracks;
        s.paste_keyframes();
        let pasted = s.session.snapshot().document;
        let destination = &pasted.composition().layers[0].effects[0];
        assert_eq!(destination.animation["amount"].keys.len(), 4);
        assert_eq!(
            destination.animation["amount"].keys[1].time,
            Time::new(1, 1).unwrap()
        );
        assert_eq!(
            destination.animation["amount"].keys[3].time,
            Time::new(3, 1).unwrap()
        );
        assert_eq!(
            pasted.composition().layers[0].tracks,
            pre_paste_layer_tracks
        );
        assert_eq!(
            Document::parse(&pasted.serialize().unwrap()).unwrap(),
            pasted
        );
        s.session.undo(s.session.revision()).unwrap();
        assert_eq!(
            s.layer().unwrap().effects[0].animation["amount"].keys.len(),
            2
        );
        s.session.redo(s.session.revision()).unwrap();
        assert_eq!(
            s.layer().unwrap().effects[0].animation["amount"].keys.len(),
            4
        );
    }

    #[test]
    fn effect_key_paste_validates_identity_property_and_replaces_collisions_atomically() {
        let doc = effect_scene();
        let layer_id = &doc.composition().layers[0].id;
        let source = &doc.composition().layers[0].effects[0];
        let mut copied_amount = source.animation["amount"].clone();
        copied_amount.interpolation = "smooth".into();
        copied_amount.keys[0].tangents = Some(aetherflow_headless::document::TemporalTangents {
            incoming: [0.2, 0.3],
            outgoing: [0.4, 0.5],
            ..Default::default()
        });
        let clip = EffectKeyClipboard {
            kind: source.kind.clone(),
            plugin_id: None,
            tracks: vec![copied_amount],
        };
        assert!(
            pasted_effect_keys(
                &doc,
                &clip,
                layer_id,
                0,
                "threshold",
                Time::new(0, 1).unwrap()
            )
            .is_err(),
            "a one-property paste must match the selected destination row"
        );
        let mut wrong_plugin = clip.clone();
        wrong_plugin.plugin_id = Some("studio.example.mismatched-plugin".into());
        assert!(
            pasted_effect_keys(
                &doc,
                &wrong_plugin,
                layer_id,
                0,
                "amount",
                Time::new(0, 1).unwrap()
            )
            .is_err(),
            "a plugin mismatch must be rejected even when effect kind matches"
        );
        let mut wrong_kind = clip.clone();
        wrong_kind.kind = "blur".into();
        assert!(pasted_effect_keys(
            &doc,
            &wrong_kind,
            layer_id,
            0,
            "amount",
            Time::new(0, 1).unwrap()
        )
        .is_err());
        let (pasted, selection) =
            pasted_effect_keys(&doc, &clip, layer_id, 0, "amount", Time::new(0, 1).unwrap())
                .unwrap();
        let amount = &pasted.composition().layers[0].effects[0].animation["amount"];
        assert_eq!(
            amount.keys.len(),
            2,
            "colliding times replace rather than duplicate"
        );
        assert_eq!(amount.keys[0].value, serde_json::json!(1.0));
        assert_eq!(amount.keys[1].value, serde_json::json!(3.0));
        assert_eq!(amount.interpolation, "smooth");
        assert_eq!(
            amount.keys[0].tangents,
            Some(aetherflow_headless::document::TemporalTangents {
                incoming: [0.2, 0.3],
                outgoing: [0.4, 0.5],
                ..Default::default()
            })
        );
        assert_eq!(selection.len(), 2);
        assert_eq!(
            pasted.composition().layers[0].tracks,
            doc.composition().layers[0].tracks
        );

        let mut multi = clip.clone();
        multi.tracks.push(source.animation["threshold"].clone());
        let mut destination_without_threshold = doc.clone();
        destination_without_threshold.composition_mut().layers[0].effects[1]
            .animation
            .remove("threshold");
        let (mapped, _) = pasted_effect_keys(
            &destination_without_threshold,
            &multi,
            layer_id,
            1,
            "amount",
            Time::new(1, 1).unwrap(),
        )
        .unwrap();
        let destination = &mapped.composition().layers[0].effects[1];
        assert!(destination.animation.contains_key("threshold"));
        assert_eq!(destination.animation["threshold"].keys.len(), 2);
        assert_eq!(destination.animation["amount"].keys.len(), 4);
        assert_eq!(
            mapped.composition().layers[0].tracks,
            destination_without_threshold.composition().layers[0].tracks
        );
    }

    #[test]
    fn effect_clipboard_refuses_mixed_or_multiple_effect_sources_without_deleting() {
        let mut s = studio();
        let layer = s.selected.clone();
        s.session = Session::new(effect_scene()).unwrap();
        s.selected = layer.clone();
        s.select_effect_property_keys(&layer, 0, "amount", false);
        s.select_property_keys(&layer, "opacity", true);
        let before = s.session.snapshot().document;
        assert!(!s.copy_keyframes());
        assert!(s.status.contains("one effect"));
        assert!(s.authoring.key_clipboard.is_none());
        s.cut_selected_keyframes();
        assert_eq!(
            s.session.snapshot().document,
            before,
            "a refused mixed Cut is atomic"
        );

        s.select_effect_property_keys(&layer, 0, "amount", false);
        s.select_effect_property_keys(&layer, 1, "amount", true);
        assert!(!s.copy_keyframes());
        assert!(s.status.contains("one effect"));
        assert!(s.authoring.key_clipboard.is_none());
    }
}
