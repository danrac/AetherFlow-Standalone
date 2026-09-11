use super::*;
use authoring::TextDraft;
#[derive(Clone)]
pub struct FontChoice {
    pub label: String,
    pub family: String,
    pub path: String,
    pub weight: u16,
    pub style: String,
}
fn system_fonts() -> Vec<FontChoice> {
    fn scan(dir: &std::path::Path, depth: usize, fonts: &mut Vec<FontChoice>) {
        if depth > 8 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                scan(&path, depth + 1, fonts);
                continue;
            }
            if !path.extension().is_some_and(|e| {
                ["ttf", "otf", "ttc", "otc"]
                    .iter()
                    .any(|s| e.to_string_lossy().eq_ignore_ascii_case(s))
            }) {
                continue;
            }
            let Ok(data) = std::fs::read(&path) else {
                continue;
            };
            let mut db = resvg::usvg::fontdb::Database::new();
            db.load_font_data(data);
            for f in db.faces() {
                if let Some((family, _)) = f.families.first() {
                    fonts.push(FontChoice {
                        label: f.post_script_name.clone(),
                        family: family.clone(),
                        path: path.display().to_string(),
                        weight: f.weight.0,
                        style: format!("{:?}", f.style).to_lowercase(),
                    });
                }
            }
        }
    }
    let mut fonts = vec![];
    for path in ["/System/Library/Fonts", "/Library/Fonts"] {
        scan(std::path::Path::new(path), 0, &mut fonts);
    }
    if let Some(home) = std::env::var_os("HOME") {
        scan(&PathBuf::from(home).join("Library/Fonts"), 0, &mut fonts);
    }
    fonts.sort_by_key(|f| f.label.to_lowercase());
    fonts.dedup_by(|a, b| a.label == b.label);
    fonts
}
impl Studio {
    pub(super) fn font_fields(&mut self, ui: &mut egui::Ui, draft: &mut TextDraft) -> bool {
        if !self.authoring.fonts_loaded {
            self.authoring.fonts = system_fonts();
            self.authoring.fonts_loaded = true;
        }
        let before = serde_json::to_value(&*draft).unwrap();
        let label = self
            .authoring
            .fonts
            .iter()
            .find(|f| {
                f.path == draft.font
                    && (draft.family.is_empty() || f.family == draft.family)
                    && f.weight == draft.weight
                    && f.style == draft.font_style
            })
            .map(|f| f.label.clone())
            .unwrap_or_else(|| {
                PathBuf::from(&draft.font)
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            });
        egui::ComboBox::from_id_salt("text_font")
            .width(ui.available_width().min(260.))
            .selected_text(label)
            .show_ui(ui, |ui| {
                ui.text_edit_singleline(&mut self.authoring.font_search);
                egui::ScrollArea::vertical()
                    .max_height(240.)
                    .show(ui, |ui| {
                        let filter = self.authoring.font_search.to_lowercase();
                        for font in &self.authoring.fonts {
                            if font.label.to_lowercase().contains(&filter)
                                && ui
                                    .selectable_label(
                                        draft.font == font.path
                                            && draft.family == font.family
                                            && draft.weight == font.weight
                                            && draft.font_style == font.style,
                                        &font.label,
                                    )
                                    .clicked()
                            {
                                draft.font = font.path.clone();
                                draft.family = font.family.clone();
                                draft.weight = font.weight;
                                draft.font_style = font.style.clone();
                                ui.close();
                            }
                        }
                    });
            });
        ui.horizontal(|ui| {
            if ui
                .small_button("Install fonts…")
                .on_hover_text("Open font files in Font Book; install there, then Refresh")
                .clicked()
            {
                if let Some(paths) = rfd::FileDialog::new()
                    .add_filter("Fonts", &["ttf", "otf", "ttc"])
                    .pick_files()
                {
                    match std::process::Command::new("/usr/bin/open")
                        .arg("-a")
                        .arg("Font Book")
                        .args(paths)
                        .spawn()
                    {
                        Ok(_) => {
                            self.status = "Install in Font Book, then Refresh fonts here".into()
                        }
                        Err(e) => self.status = e.to_string(),
                    }
                }
            }
            if ui.small_button("Refresh").clicked() {
                self.authoring.fonts = system_fonts();
            }
        });
        icons::property_row(ui, "Size", |ui| {
            ui.add(
                icons::Number::new(&mut draft.size)
                    .range(1.0..=512.)
                    .suffix(" px"),
            );
        });
        icons::property_row(ui, "Tracking", |ui| {
            ui.add(
                icons::Number::new(&mut draft.spacing)
                    .range(-30.0..=100.)
                    .speed(0.1),
            );
        });
        ui.horizontal(|ui| {
            ui.label("Align");
            for (id, label) in [("start", "Left"), ("middle", "Center"), ("end", "Right")] {
                ui.selectable_value(&mut draft.alignment, id.into(), label);
            }
        });
        ui.horizontal(|ui| {
            ui.label("Fill");
            ui.color_edit_button_srgba_unmultiplied(&mut draft.color);
        });
        ui.horizontal(|ui| {
            ui.label("Stroke");
            ui.color_edit_button_srgba_unmultiplied(&mut draft.stroke);
            ui.add(
                icons::Number::new(&mut draft.stroke_width)
                    .range(0.0..=100.)
                    .speed(0.1)
                    .suffix(" px"),
            );
        });
        before != serde_json::to_value(draft).unwrap()
    }
    pub(super) fn begin_live_text(&mut self) {
        let doc = self.session.snapshot().document;
        let Some(layer) = self.layer() else { return };
        let Some(draft) = layer
            .source
            .as_ref()
            .and_then(|id| aetherflow_headless::text::source(&doc, id))
        else {
            self.status = "Select a text layer".into();
            return;
        };
        self.ux.prefs.hidden_panels.remove("Composition");
        self.ux.prefs.hidden_panels.remove("Font");
        self.authoring.text = Some(draft);
        self.authoring.live_layer = Some(layer.id);
        self.authoring.live_focus = true;
        self.authoring.live_session = self.session.snapshot().session_id;
        self.authoring.font_open = true;
        self.playing = false;
    }
    pub(super) fn apply_text_selection(
        &mut self,
        old: &TextDraft,
        new: &TextDraft,
    ) -> Result<(), String> {
        if !self.flush_fields() {
            return Err("Finish the property edit first".into());
        }
        let mut doc = self.session.snapshot().document;
        let ids = self.selected_ids();
        for id in ids {
            let Some(source) = doc
                .composition()
                .layers
                .iter()
                .find(|l| l.id == id)
                .and_then(|l| l.source.clone())
            else {
                continue;
            };
            let Some(mut draft) = aetherflow_headless::text::source(&doc, &source) else {
                continue;
            };
            // Only changed attributes are propagated; each layer retains its own characters.
            if old.font != new.font
                || old.family != new.family
                || old.weight != new.weight
                || old.font_style != new.font_style
            {
                draft.font = new.font.clone();
                draft.family = new.family.clone();
                draft.weight = new.weight;
                draft.font_style = new.font_style.clone();
            }
            if old.size != new.size {
                draft.size = new.size;
            }
            if old.spacing != new.spacing {
                draft.spacing = new.spacing;
            }
            if old.alignment != new.alignment {
                draft.alignment = new.alignment.clone();
            }
            if old.color != new.color {
                draft.color = new.color;
            }
            if old.stroke != new.stroke {
                draft.stroke = new.stroke;
            }
            if old.stroke_width != new.stroke_width {
                draft.stroke_width = new.stroke_width;
            }
            doc = update_layer_text(
                &doc,
                &id,
                &draft,
                &aetherflow_headless::media::media_directory(&self.path),
                self.frame,
            )?;
        }
        self.replace_project(doc);
        self.authoring.text = None;
        self.authoring.live_layer = None;
        Ok(())
    }
    pub(super) fn font_panel(&mut self, ui: &mut egui::Ui) {
        let doc = self.session.snapshot().document;
        let ids = self.selected_ids();
        let drafts: Vec<_> = doc
            .composition()
            .layers
            .iter()
            .filter(|l| ids.contains(&l.id))
            .filter_map(|l| {
                l.source
                    .as_ref()
                    .and_then(|id| aetherflow_headless::text::source(&doc, id))
            })
            .collect();
        let Some(mut draft) = drafts.first().cloned() else {
            ui.label("Select text layers to edit their typography.");
            return;
        };
        ui.small(format!("{} selected text layer(s)", drafts.len()));
        if drafts.len() > 1 {
            ui.small("Values show the first selection; changed attributes apply to all.");
        }
        let old = draft.clone();
        if self.font_fields(ui, &mut draft) {
            if let Err(e) = self.apply_text_selection(&old, &draft) {
                self.status = e;
            }
        }
        if drafts.len() == 1 && ui.button("Edit in Composition").clicked() {
            self.begin_live_text();
        }
    }
    pub(super) fn live_text_overlay(
        &mut self,
        ui: &mut egui::Ui,
        doc: &Document,
        canvas: Rect,
        scale: f32,
    ) {
        if self.authoring.live_session != self.session.snapshot().session_id {
            self.authoring.live_layer = None;
            self.authoring.text = None;
        }
        let Some(id) = self.authoring.live_layer.clone() else {
            return;
        };
        let Some(layer) = doc.composition().layers.iter().find(|l| l.id == id) else {
            self.authoring.text = None;
            self.authoring.live_layer = None;
            return;
        };
        let Some(mut draft) = self.authoring.text.take() else {
            return;
        };
        let world = parenting::point(parenting::world(doc, layer, self.time()).unwrap(), [0., 0.]);
        let pos = canvas.min + egui::vec2(world[0] as f32, world[1] as f32) * scale;
        let mut done = false;
        let mut changed = false;
        let clip = ui.clip_rect();
        egui::Area::new(egui::Id::new("live_type_editor"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ui.ctx(), |ui| {
                ui.set_clip_rect(clip.intersect(ui.clip_rect()));
                egui::Frame::new()
                    .fill(Color32::from_black_alpha(210))
                    .stroke(egui::Stroke::new(1., Color32::from_rgb(170, 145, 225)))
                    .inner_margin(6)
                    .show(ui, |ui| {
                        let response = ui.add(
                            egui::TextEdit::multiline(&mut draft.content)
                                .desired_width(320.)
                                .desired_rows(2)
                                .font(egui::FontId::proportional(
                                    (draft.size as f32 * scale).clamp(14., 48.),
                                )),
                        );
                        if self.authoring.live_focus {
                            response.request_focus();
                            self.authoring.live_focus = false;
                        }
                        changed = response.changed();
                        ui.horizontal(|ui| {
                            ui.small("Live text · Enter for new line");
                            if ui.small_button("Done").clicked() {
                                done = true;
                            }
                        });
                    });
            });
        if changed {
            match update_layer_text(
                &self.session.snapshot().document,
                &id,
                &draft,
                &aetherflow_headless::media::media_directory(&self.path),
                self.frame,
            ) {
                Ok(next) => {
                    draft.source = next
                        .composition()
                        .layers
                        .iter()
                        .find(|l| l.id == id)
                        .and_then(|l| l.source.clone());
                    self.replace_project(next);
                    self.authoring.text_error.clear();
                }
                Err(e) => self.authoring.text_error = e,
            }
        }
        if !self.authoring.text_error.is_empty() {
            self.status = self.authoring.text_error.clone();
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            done = true;
        }
        if done {
            self.authoring.live_layer = None;
        } else {
            self.authoring.text = Some(draft);
        }
    }
}
pub(super) fn update_layer_text(
    doc: &Document,
    id: &str,
    draft: &TextDraft,
    directory: &std::path::Path,
    frame: i64,
) -> Result<Document, String> {
    let mut base = doc.clone();
    let source = base
        .composition()
        .layers
        .iter()
        .find(|l| l.id == id)
        .and_then(|l| l.source.clone())
        .ok_or("Text layer missing")?;
    let count = base
        .compositions
        .iter()
        .flat_map(|c| &c.layers)
        .filter(|l| l.source.as_ref() == Some(&source))
        .count();
    let mut draft = draft.clone();
    if count > 1 {
        let new = editor::unique_layer_id(&base);
        let mut asset = base
            .assets
            .iter()
            .find(|a| a.id == source)
            .ok_or("Text source missing")?
            .clone();
        asset.id = new.clone();
        base.assets.push(asset);
        base.composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap()
            .source = Some(new.clone());
        draft.source = Some(new);
    } else {
        draft.source = Some(source);
    }
    let (mut next, _, _) = authoring::build_text(&base, &draft, directory, frame)?;
    let layer = next
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == id)
        .unwrap();
    layer.name = draft
        .content
        .lines()
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("Text")
        .chars()
        .take(60)
        .collect();
    next.validate().map_err(|e| e.to_string())?;
    Ok(next)
}
impl Studio {
    pub(super) fn panel_visibility(&self) -> Vec<(String, String, bool)> {
        [
            ("project", "Project", self.show_layers),
            ("timeline", "Timeline", true),
            ("composition", "Composition", true),
            ("properties", "Properties", self.show_inspector),
            ("font", "Font", self.authoring.font_open),
            ("effects", "Effects", self.ux.effects_open),
            ("item", "Item viewer", self.ux.split_item),
            ("queue", "Render Queue", self.alpha.queue_open),
            ("nodes", "Node Editor", self.authoring.nodes.open),
        ]
        .into_iter()
        .map(|(key, name, open)| {
            (
                key.into(),
                name.into(),
                open && !self.ux.prefs.hidden_panels.contains(name),
            )
        })
        .collect()
    }
    pub(super) fn toggle_authoring_panel(&mut self, key: &str) {
        let Some((_, name, visible)) = self
            .panel_visibility()
            .into_iter()
            .find(|(k, _, _)| k == key)
        else {
            return;
        };
        if visible {
            self.ux.panel_regions.remove(&name);
            self.ux.prefs.hidden_panels.insert(name);
        } else {
            self.ux.prefs.hidden_panels.remove(&name);
            match key {
                "project" => self.show_layers = true,
                "properties" => self.show_inspector = true,
                "font" => self.authoring.font_open = true,
                "effects" => self.ux.effects_open = true,
                "item" => self.ux.split_item = true,
                "queue" => self.alpha.queue_open = true,
                "nodes" => self.authoring.nodes.open = true,
                _ => (),
            }
        }
        if key == "queue" {
            self.alpha.queue_open = !visible;
            self.ux.prefs.hidden_panels.remove("Render Queue");
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn studio() -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        s.path = std::env::temp_dir()
            .join(format!("afs-text-{}.json", s.session.snapshot().session_id))
            .display()
            .to_string();
        s.sync_fields();
        s
    }
    #[test]
    fn text_has_tight_bounds_stroke_and_portable_render() {
        let d = editor::demo();
        let dir = std::env::temp_dir().join("afs-text-bounds-016");
        let mut draft = TextDraft {
            content: "Hi".into(),
            size: 40.,
            ..Default::default()
        };
        let (plain, id, _) = authoring::build_text(&d, &draft, &dir, 0).unwrap();
        let size = plain.assets.iter().find(|a| a.id == id).unwrap().size;
        assert!(size[0] < 100. && size[1] < 60.);
        assert_eq!(
            plain.assets.iter().find(|a| a.id == id).unwrap().kind,
            "text"
        );
        draft.stroke_width = 8.;
        draft.stroke = [255, 0, 0, 255];
        let (stroke, id, _) = authoring::build_text(&d, &draft, &dir, 0).unwrap();
        let asset = stroke.assets.iter().find(|a| a.id == id).unwrap();
        assert!(asset.size[0] > size[0] && asset.size[1] > size[1]);
        let raster =
            aetherflow_headless::media::raster_object(asset, Time::new(0, 1).unwrap(), None)
                .unwrap();
        assert!(raster
            .rgba
            .chunks_exact(4)
            .any(|p| p[0] > 200 && p[1] < 100 && p[3] > 0));
        assert_eq!(
            Document::parse(&stroke.serialize().unwrap()).unwrap(),
            stroke
        );
    }
    #[test]
    fn editing_one_text_instance_does_not_change_an_unselected_instance() {
        let d = editor::demo();
        let dir = std::env::temp_dir().join("afs-text-instance-016");
        let (d, source, layer) = authoring::build_text(&d, &TextDraft::default(), &dir, 0).unwrap();
        let layer = layer.unwrap();
        let (_, Command::ReplaceDocument { document: d }) =
            editor::instance_at(&d, &source, 0).unwrap()
        else {
            panic!()
        };
        let mut draft = aetherflow_headless::text::source(&d, &source).unwrap();
        draft.content = "Independent".into();
        let edited = update_layer_text(&d, &layer, &draft, &dir, 0).unwrap();
        let new = edited
            .composition()
            .layers
            .iter()
            .find(|l| l.id == layer)
            .unwrap()
            .source
            .as_ref()
            .unwrap();
        assert_ne!(new, &source);
        assert_eq!(
            aetherflow_headless::text::source(&edited, &source)
                .unwrap()
                .content,
            "Your text"
        );
        assert_eq!(
            aetherflow_headless::text::source(&edited, new)
                .unwrap()
                .content,
            "Independent"
        );
    }
    #[test]
    fn font_changes_apply_to_selected_texts_atomically_without_copying_characters() {
        let mut s = studio();
        s.save_text(&TextDraft {
            content: "One".into(),
            ..Default::default()
        })
        .unwrap();
        let first = s.selected.clone();
        s.save_text(&TextDraft {
            content: "Two".into(),
            ..Default::default()
        })
        .unwrap();
        let second = s.selected.clone();
        s.ux.selected = std::collections::BTreeSet::from([first.clone(), second.clone()]);
        let before = s.session.snapshot().document;
        let old = TextDraft::default();
        let new = TextDraft {
            size: 32.,
            stroke_width: 2.,
            ..Default::default()
        };
        s.apply_text_selection(&old, &new).unwrap();
        let after = s.session.snapshot().document;
        for (id, content) in [(first, "One"), (second, "Two")] {
            let source = after
                .composition()
                .layers
                .iter()
                .find(|l| l.id == id)
                .unwrap()
                .source
                .as_ref()
                .unwrap();
            let draft = aetherflow_headless::text::source(&after, source).unwrap();
            assert_eq!(draft.size, 32.);
            assert_eq!(draft.stroke_width, 2.);
            assert_eq!(draft.content, content);
        }
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn every_panel_can_be_hidden_reopened_and_restored_without_editing_document() {
        let mut s = studio();
        let before = s.session.snapshot().document;
        for key in [
            "project",
            "composition",
            "timeline",
            "properties",
            "font",
            "effects",
            "item",
            "queue",
        ] {
            if !s
                .panel_visibility()
                .iter()
                .find(|(k, _, _)| k == key)
                .unwrap()
                .2
            {
                s.toggle_authoring_panel(key);
            }
            assert!(
                s.panel_visibility()
                    .iter()
                    .find(|(k, _, _)| k == key)
                    .unwrap()
                    .2
            );
            s.toggle_authoring_panel(key);
            assert!(
                !s.panel_visibility()
                    .iter()
                    .find(|(k, _, _)| k == key)
                    .unwrap()
                    .2
            );
            s.toggle_authoring_panel(key);
            assert!(
                s.panel_visibility()
                    .iter()
                    .find(|(k, _, _)| k == key)
                    .unwrap()
                    .2
            );
        }
        assert_eq!(before, s.session.snapshot().document);
    }
    #[test]
    fn typing_in_composition_updates_live_source_without_an_apply_dialog() {
        let mut s = studio();
        s.save_text(&TextDraft {
            content: "Before".into(),
            ..Default::default()
        })
        .unwrap();
        s.begin_live_text();
        let ctx = egui::Context::default();
        let frame = |s: &mut Studio, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 800.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let doc = s.session.snapshot().document;
                    s.live_text_overlay(
                        ui,
                        &doc,
                        Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000., 700.)),
                        1.,
                    );
                },
            );
            output.textures_delta.clear();
        };
        frame(&mut s, vec![]);
        frame(&mut s, vec![]);
        frame(&mut s, vec![egui::Event::Text(" LIVE".into())]);
        let doc = s.session.snapshot().document;
        let source = s.layer().unwrap().source.unwrap();
        assert!(aetherflow_headless::text::source(&doc, &source)
            .unwrap()
            .content
            .contains("LIVE"));
        assert!(!s.dialog_open());
    }
    #[test]
    fn installed_font_catalog_has_readable_families_and_variants() {
        let fonts = system_fonts();
        assert!(!fonts.is_empty());
        assert!(fonts.iter().any(|f| f.family == "Arial"));
        assert!(fonts
            .iter()
            .all(|f| !f.family.is_empty() && std::path::Path::new(&f.path).is_file()));
    }
}
