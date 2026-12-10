use super::*;
const DISPLAY: &str = "org.aetherflow.display";
pub(super) fn timecode(doc: &Document) -> bool {
    doc.extensions
        .get(DISPLAY)
        .and_then(|v| v.get("timecode"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}
pub(super) fn frame_label(doc: &Document, frame: i64) -> String {
    if !timecode(doc) {
        return frame.to_string();
    }
    let fps = (doc.composition().fps.seconds().round() as i64).max(1);
    let f = frame.max(0);
    format!(
        "{:02}:{:02}:{:02}:{:02}",
        f / fps / 3600,
        f / fps / 60 % 60,
        f / fps % 60,
        f % fps
    )
}
pub(super) fn background(doc: &Document) -> Option<[u8; 3]> {
    serde_json::from_value(
        doc.extensions
            .get(DISPLAY)?
            .get("backgrounds")?
            .get(&doc.composition().id)?
            .clone(),
    )
    .ok()
}
impl Studio {
    pub(super) fn time_display_settings(&mut self, ui: &mut egui::Ui) {
        let mut doc = self.session.snapshot().document;
        let old = timecode(&doc);
        let mut enabled = old;
        egui::ComboBox::from_label("Time display")
            .selected_text(if enabled { "Timecode" } else { "Frames" })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut enabled, false, "Frames");
                ui.selectable_value(&mut enabled, true, "Timecode (non-drop-frame)");
            });
        if enabled != old {
            let value = doc
                .extensions
                .entry(DISPLAY.into())
                .or_insert_with(|| serde_json::json!({}));
            value["timecode"] = enabled.into();
            self.replace_project(doc);
        }
    }
    pub(super) fn time_field(&mut self, ui: &mut egui::Ui, doc: &Document, frames: i64) {
        if timecode(doc) {
            ui.monospace(frame_label(doc, self.frame))
                .on_hover_text("Non-drop-frame timecode · Drag the ruler to scrub");
        } else if ui
            .add(
                icons::Number::new(&mut self.frame)
                    .range(0..=frames - 1)
                    .prefix("Frame "),
            )
            .changed()
        {
            self.playing = false;
        }
    }
    pub(super) fn primitive_item_controls(&mut self, ui: &mut egui::Ui, id: &str) -> bool {
        let doc = self.session.snapshot().document;
        let Some(item) = doc
            .assets
            .iter()
            .find(|a| a.id == id && a.primitive.is_some())
        else {
            return false;
        };
        let mut primitive = item.primitive.clone().unwrap();
        let mut settings = primitive.source.clone().unwrap_or_default();
        let mut name = item.name.clone();
        let before = (primitive.clone(), settings.clone(), name.clone());
        egui::CollapsingHeader::new("3D source")
            .id_salt((id, "primitive-source"))
            .default_open(true)
            .show(ui, |ui| {
                icons::property_row(ui, "Name", |ui| {
                    ui.text_edit_singleline(&mut name);
                });
                icons::property_row(ui, "Geometry", |ui| {
                    egui::ComboBox::from_id_salt((id, "geometry"))
                        .selected_text(&primitive.kind)
                        .show_ui(ui, |ui| {
                            for kind in ["cube", "sphere", "cylinder"] {
                                ui.selectable_value(&mut primitive.kind, kind.into(), kind);
                            }
                        });
                });
                if primitive.kind != "cube" {
                    icons::property_row(ui, "Segments", |ui| {
                        ui.add(icons::Number::new(&mut primitive.segments).range(8..=64));
                    });
                }
                for (i, axis) in ["Source scale X", "Source scale Y", "Source scale Z"]
                    .iter()
                    .enumerate()
                {
                    icons::property_row(ui, axis, |ui| {
                        ui.add(
                            icons::Number::new(&mut settings.scale[i])
                                .range(0.001..=1000.)
                                .speed(0.01),
                        );
                    });
                }
                icons::property_row(ui, "Source color", |ui| {
                    icons::color_picker(ui, &mut settings.color);
                });
                ui.small("Shared geometry · layer transforms stay independent");
                ui.small("Source color edits update every instance of this item.");
            });
        if before != (primitive.clone(), settings.clone(), name.clone()) {
            primitive.source = Some(settings);
            match aetherflow_headless::primitives::edit_source(&doc, id, name, primitive) {
                Ok(document) => self.apply(vec![Command::ReplaceDocument { document }]),
                Err(e) => self.status = e.to_string(),
            }
        }
        true
    }
    pub(super) fn visual_item_controls(&mut self, ui: &mut egui::Ui, id: &str) -> bool {
        let doc = self.session.snapshot().document;
        let Some(item) = doc.assets.iter().find(|a| a.id == id && a.kind == "solid") else {
            return false;
        };
        egui::CollapsingHeader::new(if item.shape.is_some() {
            "Shape source"
        } else {
            "Solid source"
        })
        .id_salt((id, "visual-source"))
        .default_open(true)
        .show(ui, |ui| {
            ui.label(&item.name);
            let mut size = item.size;
            let mut color = item.color_linear.map(|v| v as f32);
            let mut changed = false;
            egui::Grid::new((id, "source-values")).show(ui, |ui| {
                ui.label("Width");
                changed |= ui
                    .add(icons::Number::new(&mut size[0]).range(1.0..=8192.))
                    .changed();
                ui.end_row();
                ui.label("Height");
                changed |= ui
                    .add(icons::Number::new(&mut size[1]).range(1.0..=8192.))
                    .changed();
                ui.end_row();
                ui.label("Color · linear RGB");
                changed |= ui.color_edit_button_rgba_unmultiplied(&mut color).changed();
                ui.end_row();
            });
            ui.small("Shared source · updates all instances");
            if changed {
                match editor::visual_item(&doc, id, size, color.map(|v| v as f64)) {
                    Ok(document) => self.apply(vec![Command::ReplaceDocument { document }]),
                    Err(e) => self.status = e.to_string(),
                }
            }
        });
        true
    }
    pub(super) fn project_comp_properties(&mut self, ui: &mut egui::Ui) -> bool {
        if !self.ux.inspector_project {
            return false;
        }
        if self.primitive_item_controls(ui, &self.project_selection.clone())
            || self.visual_item_controls(ui, &self.project_selection.clone())
        {
            return true;
        }
        let mut doc = self.session.snapshot().document;
        let Some(index) = doc
            .compositions
            .iter()
            .position(|c| c.id == self.project_selection)
        else {
            return false;
        };
        let id = doc.compositions[index].id.clone();
        let changed = composition_properties(ui, &mut doc, &id);
        if changed {
            let validation = doc.validate().and_then(|()| {
                let mut check = doc.clone();
                check.active_composition = Some(id);
                editor::timeline_frames(&check).map(|_| ())
            });
            match validation {
                Ok(()) => {
                    let refreshed = if doc
                        .extensions
                        .contains_key(aetherflow_headless::workflows::EXT)
                    {
                        aetherflow_headless::workflows::read(&doc)
                            .and_then(|book| aetherflow_headless::workflows::store(&mut doc, &book))
                    } else {
                        Ok(())
                    };
                    match refreshed {
                        Ok(()) => self.replace_project(doc),
                        Err(error) => self.status = error,
                    }
                }
                Err(e) => self.status = e.to_string(),
            }
        }
        true
    }
}

pub(super) fn composition_properties(ui: &mut egui::Ui, doc: &mut Document, id: &str) -> bool {
    let Some(index) = doc.compositions.iter().position(|c| c.id == id) else {
        return false;
    };
    let c = &mut doc.compositions[index];
    ui.strong("Composition");
    let mut changed = false;
    ui.push_id(("project_comp_properties", id), |ui| {
        icons::property_row(ui, "Name", |ui| {
            changed |= ui
                .add(
                    egui::TextEdit::singleline(&mut c.name)
                        .desired_width((ui.available_width() - 8.).max(0.)),
                )
                .changed();
        });
        icons::property_row(ui, "Width", |ui| {
            changed |= ui
                .add(
                    icons::Number::new(&mut c.width)
                        .range(1..=4096)
                        .suffix(" px"),
                )
                .changed();
        });
        icons::property_row(ui, "Height", |ui| {
            changed |= ui
                .add(
                    icons::Number::new(&mut c.height)
                        .range(1..=4096)
                        .suffix(" px"),
                )
                .changed();
        });
        icons::property_row(ui, "Frame rate", |ui| {
            egui::ComboBox::from_id_salt(("project_comp_fps", id))
                .width(ui.available_width())
                .selected_text(format!("{:.3}", c.fps.seconds()))
                .show_ui(ui, |ui| {
                    for (n, d) in [
                        (24, 1),
                        (25, 1),
                        (30, 1),
                        (60, 1),
                        (24000, 1001),
                        (30000, 1001),
                        (60000, 1001),
                    ] {
                        let fps = Time::new(n, d).unwrap();
                        changed |= ui
                            .selectable_value(&mut c.fps, fps, format!("{:.3}", fps.seconds()))
                            .changed();
                    }
                });
        });
        let mut seconds = c.duration.seconds();
        let duration = icons::property_row(ui, "Duration", |ui| {
            ui.add(
                icons::Number::new(&mut seconds)
                    .range(0.001..=3600.)
                    .speed(0.1)
                    .suffix(" s"),
            )
        });
        if duration.changed() {
            c.duration = Time::new((seconds * 1000000.).round() as i64, 1000000).unwrap();
            changed = true;
        }
    });
    changed |= alpha::scene_quality(ui, &mut c.scene_samples);
    changed |= alpha::motion_settings(ui, &mut c.motion_blur);
    if c.scene_samples > 1 {
        editor::feature(doc, "scene-antialias.v1");
        if doc.compositions.iter().any(|c| c.scene_samples >= 16) {
            editor::feature(doc, "scene-quality.v1");
        }
    }
    editor::feature(doc, "motion-blur.v1");
    let mut color: [u8; 3] = doc
        .extensions
        .get(DISPLAY)
        .and_then(|v| v.get("backgrounds"))
        .and_then(|v| v.get(id))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or([0, 0, 0]);
    ui.horizontal(|ui| {
        ui.label("Background");
        if ui.color_edit_button_srgb(&mut color).changed() {
            let display = doc
                .extensions
                .entry(DISPLAY.into())
                .or_insert_with(|| serde_json::json!({}));
            if display.get("backgrounds").is_none() {
                display["backgrounds"] = serde_json::json!({});
            }
            display["backgrounds"][id] = serde_json::json!(color);
            changed = true;
        }
    });
    ui.small("Background is for the viewer. Exports retain transparency.");
    changed
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_mode_roundtrip_preserves_frame_arithmetic() {
        let mut d = editor::blank();
        let count = editor::timeline_frames(&d).unwrap();
        assert_eq!(frame_label(&d, 25), "25");
        d.extensions
            .insert(DISPLAY.into(), serde_json::json!({"timecode":true}));
        d.composition_mut().fps = Time::new(30000, 1001).unwrap();
        assert_eq!(frame_label(&d, 1800), "00:01:00:00");
        d.composition_mut().fps = Time::new(24, 1).unwrap();
        assert_eq!(frame_label(&d, 25), "00:00:01:01");
        let round: Document = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        assert!(timecode(&round));
        assert_eq!(editor::timeline_frames(&round).unwrap(), count);
    }
}
#[cfg(test)]
mod source_tests {
    use super::*;
    #[test]
    fn selected_primitive_root_exposes_properties_without_layer_selection() {
        for kind in ["cube", "sphere", "cylinder"] {
            let (tx, _) = mpsc::sync_channel(1);
            let (_, rx) = mpsc::sync_channel(1);
            let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
            let (mut doc, layer) =
                aetherflow_headless::primitives::add(&s.session.snapshot().document, kind).unwrap();
            let id = doc
                .composition()
                .layers
                .iter()
                .find(|l| l.id == layer)
                .unwrap()
                .source
                .clone()
                .unwrap();
            doc.composition_mut().layers.clear();
            doc.composition_mut().layer_order.clear();
            aetherflow_headless::lighting::prune(&mut doc);
            s.apply(vec![Command::ReplaceDocument { document: doc }]);
            s.project_selection = id;
            s.ux.inspector_project = true;
            let ctx = egui::Context::default();
            let mut out = ctx.run_ui(Default::default(), |ui| {
                assert!(s.project_comp_properties(ui));
            });
            out.textures_delta.clear();
            for expected in [
                "3D source",
                "Source scale X",
                "Source scale Y",
                "Source scale Z",
                "Source color",
            ] {
                assert!(
                    out.shapes.iter().any(
                        |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()==expected)
                    ),
                    "missing {expected} for {kind}"
                );
            }
        }
    }
    #[test]
    fn selected_root_item_exposes_properties_without_an_instance() {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let mut doc = s.session.snapshot().document;
        editor::materialize_sources(&mut doc).unwrap();
        let id = doc
            .assets
            .iter()
            .find(|a| a.kind == "solid")
            .unwrap()
            .id
            .clone();
        doc.composition_mut().layers.clear();
        doc.composition_mut().layer_order.clear();
        s.apply(vec![Command::ReplaceDocument { document: doc }]);
        s.project_selection = id;
        s.ux.inspector_project = true;
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            assert!(s.project_comp_properties(ui))
        });
        out.textures_delta.clear();
        for expected in ["Width", "Height", "Color · linear RGB"] {
            assert!(
                out.shapes.iter().any(
                    |shape| matches!(&shape.shape,egui::Shape::Text(t) if t.galley.text()==expected)
                ),
                "missing {expected}"
            );
        }
    }
}
