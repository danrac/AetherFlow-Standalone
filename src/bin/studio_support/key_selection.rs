use super::*;
use std::collections::BTreeSet;
pub type KeyId = (String, String, i64, i64);
pub fn key_id(layer: &str, property: &str, time: Time) -> KeyId {
    (layer.into(), property.into(), time.num, time.den)
}
impl Studio {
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
        self.authoring.graph_property = property.into();
    }
    pub(super) fn select_property_keys(&mut self, layer: &str, property: &str, add: bool) {
        if !self.flush_fields() {
            return;
        }
        if self.selected != layer {
            self.select_layer(layer);
        }
        if !add {
            self.authoring.selected_keys.clear();
        }
        let doc = self.session.snapshot().document;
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
    pub(super) fn shift_selected_keys(&mut self, frames: i64, value: Option<(&str, usize, f64)>) {
        if !self.flush_fields() {
            return;
        }
        let before = self.session.snapshot().document;
        match moved_keys(&before, &self.authoring.selected_keys, frames, value) {
            Ok((doc, selection)) => {
                self.replace_project(doc);
                self.authoring.selected_keys = selection;
            }
            Err(e) => self.status = e,
        }
    }
    pub(super) fn delete_selected_keys(&mut self) {
        if !self.flush_fields() {
            return;
        }
        let doc = self.session.snapshot().document;
        let mut commands = Vec::new();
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
                    commands.push(Command::Property {
                        layer: layer.id.clone(),
                        property: track.property.clone(),
                        value: evaluate::value(layer, &track.property, self.time()).unwrap(),
                    });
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
        }
        self.authoring.selected_keys.clear();
    }
}
pub fn moved_keys(
    doc: &Document,
    selected: &BTreeSet<KeyId>,
    delta: i64,
    value: Option<(&str, usize, f64)>,
) -> Result<(Document, BTreeSet<KeyId>), String> {
    let mut next = doc.clone();
    let fps = doc.composition().fps;
    let end_frame = doc.composition().duration.seconds() * fps.seconds();
    let times: Vec<_> = doc
        .composition()
        .layers
        .iter()
        .flat_map(|l| {
            l.tracks.iter().flat_map(move |t| {
                t.keys
                    .iter()
                    .filter(|k| selected.contains(&key_id(&l.id, &t.property, k.time)))
                    .map(move |k| k.time.seconds() * fps.seconds())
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
        for track in &mut layer.tracks {
            for key in &mut track.keys {
                if !selected.contains(&key_id(&layer.id, &track.property, key.time)) {
                    continue;
                }
                key.time = evaluate::add_time(key.time, shift).map_err(|e| e.to_string())?;
                if let Some((property, axis, amount)) = value {
                    if property == track.property {
                        if let Some(v) = key.value.as_f64() {
                            key.value = serde_json::json!(v + amount);
                        } else if let Some(v) = key.value.get(axis).and_then(|v| v.as_f64()) {
                            key.value[axis] = serde_json::json!(v + amount);
                        }
                    }
                }
                selection.insert(key_id(&layer.id, &track.property, key.time));
            }
            track.keys.sort_by(|a, b| a.time.compare(b.time));
        }
    }
    next.validate().map_err(|e| e.to_string())?;
    Ok((next, selection))
}
#[cfg(test)]
mod tests {
    use super::*;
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
}
