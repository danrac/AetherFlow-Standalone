//! Native interpolation-only edits on an existing layer animation.
use super::*;
use aetherflow_headless::document::Track;

const MODES: &[(&str, &str)] = &[("linear", "Linear"), ("smooth", "Smooth"), ("hold", "Hold")];

#[derive(Clone)]
struct Draft {
    session: u64,
    revision: u64,
    composition: String,
    layer: String,
    property: String,
    mode: String,
}

pub(super) fn supported(layer: &Layer, track: &Track) -> bool {
    !layer.scene_3d
        && layer.camera.is_none()
        && layer.light.is_none()
        && layer.modifiers.is_empty()
        && track.keys.len() >= 2
        && matches!(
            track.property.as_str(),
            "position" | "anchor" | "opacity" | "scale" | "rotation"
        )
        && !layer.expressions.keys().any(|property| {
            property == &track.property || separated_from(property, &track.property)
        })
        && !layer
            .tracks
            .iter()
            .any(|other| separated_from(&other.property, &track.property))
}

fn separated_from(property: &str, parent: &str) -> bool {
    aetherflow_headless::channels::axis(property).is_some_and(|(group, _)| group == parent)
}

fn command(draft: &Draft, layer: &Layer) -> Result<Command, &'static str> {
    if layer.id != draft.layer {
        return Err("The selected layer changed.");
    }
    interpolation_command(&draft.composition, layer, &draft.property, &draft.mode)
}

pub(super) fn interpolation_command(
    composition: &str,
    layer: &Layer,
    property: &str,
    mode: &str,
) -> Result<Command, &'static str> {
    if !MODES.iter().any(|(value, _)| *value == mode) {
        return Err("Choose a supported interpolation for the selected layer.");
    }
    let mut track = layer
        .tracks
        .iter()
        .find(|track| track.property == property && supported(layer, track))
        .cloned()
        .ok_or("The selected layer no longer has that supported animation.")?;
    if track.interpolation == mode {
        return Err("The animation already uses this interpolation.");
    }
    track.interpolation = mode.into();
    Ok(Command::InComposition {
        composition: composition.into(),
        command: Box::new(Command::Track {
            layer: layer.id.clone(),
            value: track,
        }),
    })
}

impl Studio {
    pub(super) fn motion_adjust_contents(&mut self, ui: &mut egui::Ui) {
        ui.collapsing("Adjust existing motion", |ui| {
            let key = ui.id().with("motion-adjust-draft");
            let Some(layer) = self.layer() else {
                ui.data_mut(|data| data.remove::<Draft>(key));
                ui.small("Select an animated layer.");
                return;
            };
            let tracks = layer
                .tracks
                .iter()
                .filter(|track| supported(&layer, track))
                .collect::<Vec<_>>();
            let Some(first) = tracks.first() else {
                ui.data_mut(|data| data.remove::<Draft>(key));
                ui.small("Select a 2D layer with two or more position, anchor, scale, rotation or opacity keys. Expression-driven and modifier tracks use the Graph Editor.");
                return;
            };
            let session = self.session.session_id();
            let revision = self.session.revision();
            let composition = self.session.document().composition().id.clone();
            let mut draft = ui
                .data(|data| data.get_temp::<Draft>(key))
                .filter(|draft| {
                    draft.session == session
                        && draft.revision == revision
                        && draft.composition == composition
                        && draft.layer == layer.id
                        && tracks.iter().any(|track| track.property == draft.property)
                })
                .unwrap_or_else(|| Draft {
                    session,
                    revision,
                    composition,
                    layer: layer.id.clone(),
                    property: first.property.clone(),
                    mode: first.interpolation.clone(),
                });
            let prior_property = draft.property.clone();
            egui::ComboBox::from_id_salt("motion-track")
                .selected_text(&draft.property)
                .show_ui(ui, |ui| {
                    for track in &tracks {
                        ui.selectable_value(
                            &mut draft.property,
                            track.property.clone(),
                            &track.property,
                        );
                    }
                });
            let track = tracks.iter().find(|t| t.property == draft.property).unwrap();
            if prior_property != draft.property {
                draft.mode.clone_from(&track.interpolation);
            }
            ui.small(format!(
                "{} existing keys · current interpolation {}",
                track.keys.len(),
                track.interpolation
            ));
            egui::ComboBox::from_id_salt("motion-interpolation")
                .selected_text(&draft.mode)
                .show_ui(ui, |ui| {
                    for (mode, label) in MODES {
                        ui.selectable_value(&mut draft.mode, (*mode).to_owned(), *label);
                    }
                });
            ui.small("Apply changes interpolation for this track. Key times, values and other properties stay fixed.");
            let change = command(&draft, &layer);
            let apply = ui
                .add_enabled(change.is_ok(), egui::Button::new("Apply motion adjustment"))
                .clicked();
            if apply && self.flush_fields() {
                if self.session.session_id() != draft.session
                    || self.session.revision() != draft.revision
                    || self.session.document().composition().id != draft.composition
                    || self.selected != draft.layer
                {
                    self.status = "The motion target changed. Review the current animation again.".into();
                    ui.data_mut(|data| data.remove::<Draft>(key));
                    return;
                }
                if let Ok(command) = change {
                    match self.session.apply(draft.revision, &[command]) {
                        Ok(_) => {
                            self.playing = false;
                            self.fields_for = None;
                            self.edit_started = Some(Instant::now());
                            self.status = "Motion adjustment applied · Cmd+Z to undo".into();
                            ui.data_mut(|data| data.remove::<Draft>(key));
                            return;
                        }
                        Err(error) => self.status = error.to_string(),
                    }
                }
            }
            ui.data_mut(|data| data.insert_temp(key, draft));
        });
    }
}
