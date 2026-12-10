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
        icons::property_row(ui, "Fill", |ui| {
            ui.color_edit_button_srgba_unmultiplied(&mut draft.color);
        });
        icons::property_row(ui, "Stroke", |ui| {
            ui.color_edit_button_srgba_unmultiplied(&mut draft.stroke);
        });
        icons::property_row(ui, "Stroke width", |ui| {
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
        self.begin_live_text_at(None);
    }

    pub(super) fn begin_live_text_at(&mut self, point: Option<egui::Pos2>) {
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
        self.alpha.item_view = false;
        self.ux.viewer_focus = "Timeline".into();
        if layer.scene_3d && layer.extrusion.is_some() {
            self.ux.prefs.hidden_panels.remove("Font");
            self.authoring.font_open = true;
            self.authoring.text = None;
            self.authoring.live_layer = None;
            self.playing = false;
            self.status = "Edit the title content in the Font panel".into();
            return;
        }
        self.authoring.text = Some(draft);
        self.authoring.live_layer = Some(layer.id);
        self.authoring.live_focus = true;
        self.authoring.live_caret_point = point;
        self.authoring.live_session = self.session.snapshot().session_id;
        self.authoring.text_error.clear();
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
        let extruded = doc
            .composition()
            .layers
            .iter()
            .find(|l| ids.contains(&l.id) && l.scene_3d && l.extrusion.is_some())
            .filter(|_| drafts.len() == 1);
        if let Some(layer) = extruded {
            ui.label("Text");
            if ui
                .add(egui::TextEdit::multiline(&mut draft.content).desired_rows(2))
                .changed()
            {
                match update_layer_text(
                    &doc,
                    &layer.id,
                    &draft,
                    &aetherflow_headless::media::media_directory(&self.path),
                    self.frame,
                ) {
                    Ok(next) => self.replace_project(next),
                    Err(e) => self.status = e,
                }
            }
        }
        let old = draft.clone();
        if self.font_fields(ui, &mut draft) {
            if let Err(e) = self.apply_text_selection(&old, &draft) {
                self.status = e;
            }
        }
        if drafts.len() == 1 && extruded.is_none() && ui.button("Edit in Composition").clicked() {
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
        if layer.scene_3d && layer.extrusion.is_some() {
            self.authoring.live_layer = None;
            self.authoring.text = None;
            self.authoring.font_open = true;
            return;
        }
        let Some(mut draft) = self.authoring.text.take() else {
            return;
        };
        let Ok(transform) = parenting::world(doc, layer, self.time()) else {
            self.authoring.live_layer = None;
            return;
        };
        let world = parenting::point(transform, [0., 0.]);
        let clip = canvas.intersect(ui.clip_rect());
        if !clip.is_positive() {
            self.authoring.text = Some(draft);
            return;
        }
        let pos = canvas.min + egui::vec2(world[0] as f32, world[1] as f32) * scale;
        let pos = pos.clamp(clip.min, clip.max - egui::vec2(1., 1.));
        let width = (clip.right() - pos.x).max(1.);
        let vertical_scale = transform[2].hypot(transform[3]) as f32;
        let font_size = (draft.size as f32 * scale * vertical_scale).clamp(8., 160.);
        let [r, g, b, a] = draft.color;
        let id_salt = egui::Id::new(("live-type", self.authoring.live_session, &id));
        let keyboard_done = ui.input_mut(|input| {
            input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                || input.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)
        });
        if keyboard_done {
            ui.memory_mut(|memory| memory.surrender_focus(id_salt));
            self.authoring.live_layer = None;
            return;
        }
        let opening = self.authoring.live_focus;
        let caret_point = self.authoring.live_caret_point.take();
        let response = egui::Area::new(id_salt.with("area"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                ui.set_clip_rect(clip.intersect(ui.clip_rect()));
                ui.set_max_width(width);
                let font = egui::FontId::proportional(font_size);
                let text_width = draft
                    .content
                    .lines()
                    .map(|line| {
                        ui.painter()
                            .layout_no_wrap(line.to_owned(), font.clone(), Color32::WHITE)
                            .size()
                            .x
                    })
                    .fold(font_size, f32::max);
                let mut output = egui::TextEdit::multiline(&mut draft.content)
                    .id(id_salt)
                    .desired_width((text_width + font_size * 0.25).min(width))
                    .desired_rows(1)
                    .margin(egui::Margin::ZERO)
                    .background_color(Color32::from_gray(26))
                    .text_color(Color32::from_rgba_unmultiplied(r, g, b, a))
                    .font(font)
                    .show(ui);
                if opening {
                    output.response.request_focus();
                    if let Some(point) = caret_point {
                        let caret = output.galley.cursor_from_pos(point - output.galley_pos);
                        output
                            .state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::one(caret)));
                        output.state.store(ui.ctx(), id_salt);
                    }
                }
                output.response
            })
            .inner;
        self.authoring.live_focus = false;
        let done = !opening
            && (response.lost_focus()
                || ui.input(|input| {
                    input.pointer.primary_pressed()
                        && input
                            .pointer
                            .interact_pos()
                            .is_some_and(|point| !response.rect.intersect(clip).contains(point))
                }));
        let changed = response.changed();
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
        if done {
            ui.memory_mut(|memory| memory.surrender_focus(id_salt));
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
            ("preview", "Preview", true),
            ("history", "History", self.ux.prefs.history),
            ("composition", "Composition", true),
            ("properties", "Properties", self.show_inspector),
            ("font", "Font", self.authoring.font_open),
            ("effects", "Effects", self.ux.effects_open),
            ("item", "Item viewer", self.ux.split_item),
            ("queue", "Render Queue", self.alpha.queue_open),
            ("nodes", "Node Editor", self.authoring.nodes.open),
            ("tracking", "Tracking", self.tracking.open),
            ("chroma", "Chroma Key", self.chroma.open),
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
                "history" => self.ux.prefs.history = true,
                "effects" => self.ux.effects_open = true,
                "item" => self.ux.split_item = true,
                "queue" => self.show_render_queue(),
                "nodes" => self.authoring.nodes.open = true,
                "tracking" => self.tracking.open = true,
                "chroma" => self.chroma.open = true,
                _ => (),
            }
        }
        if key == "queue" && visible {
            self.alpha.queue_open = false;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    static STUDIO_SERIAL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    fn studio() -> Studio {
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let index = STUDIO_SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let base =
            std::env::temp_dir().join(format!("afs-font-panel-{}-{}", std::process::id(), index));
        std::fs::create_dir_all(&base).unwrap();
        let mut s = Studio::from_parts(tx, rx, base.clone());
        let path = base.join("project.afp");
        // These tests intentionally use managed media next to the project.
        // Clear only this uniquely-named temporary fixture so a prior aborted
        // run cannot make the importer report a false File-exists failure.
        let _ = std::fs::remove_dir_all(aetherflow_headless::media::media_directory(
            &path.display().to_string(),
        ));
        s.path = path.display().to_string();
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
        let doc = s.session.snapshot().document;
        let layer = s.layer().unwrap();
        let world = parenting::point(parenting::world(&doc, &layer, s.time()).unwrap(), [0., 0.]);
        s.begin_live_text_at(Some(egui::pos2(world[0] as f32 + 1., world[1] as f32 + 4.)));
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
        let content = aetherflow_headless::text::source(&doc, &source)
            .unwrap()
            .content;
        assert_eq!(content, " LIVEBefore");
        frame(
            &mut s,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(s.authoring.live_layer.is_none());
        assert_eq!(s.session.snapshot().document, doc);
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
    #[test]
    fn timeline_3d_switch_extrudes_text_and_restores_with_undo() {
        let dir = std::env::temp_dir().join(format!("afs-toggle-text-{}", std::process::id()));
        let (doc, _, id) = authoring::build_text(
            &editor::blank(),
            &TextDraft {
                content: "Title".into(),
                ..Default::default()
            },
            &dir,
            0,
        )
        .unwrap();
        let id = id.unwrap();
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, dir.clone());
        s.replace_project(doc.clone());
        s.select_layer(&id);
        let doc = s.session.snapshot().document; // The editor materializes the initial background item.
        s.set_layers_3d(true);
        let enabled = s.session.snapshot().document;
        assert!(s.layer().unwrap().scene_3d);
        assert!(s.layer().unwrap().extrusion.is_some());
        aetherflow_headless::text3d::geometry(&enabled, &s.layer().unwrap()).unwrap();
        s.set_layers_3d(false);
        assert!(!s.layer().unwrap().scene_3d);
        assert!(s.layer().unwrap().extrusion.is_some());
        s.set_layers_3d(true);
        assert_eq!(s.session.snapshot().document, enabled);
        for _ in 0..3 {
            s.session.undo(s.session.revision()).unwrap();
        }
        assert_eq!(s.session.snapshot().document, doc);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn live_font_edits_rebuild_extrusion_without_baking_text() {
        let dir = std::env::temp_dir().join(format!("afs-live-extrusion-{}", std::process::id()));
        let draft = TextDraft {
            content: "BO 8".into(),
            size: 60.,
            ..Default::default()
        };
        let (doc, _, id) = authoring::build_text(&editor::blank(), &draft, &dir, 0).unwrap();
        let id = id.unwrap();
        let extruded =
            aetherflow_headless::text3d::set(&doc, &id, Some(Default::default())).unwrap();
        let (copy, commands) = editor::duplicate(&extruded, &id).unwrap();
        let mut session = aetherflow_headless::session::Session::new(extruded).unwrap();
        session.apply(session.revision(), &commands).unwrap();
        let extruded = session.snapshot().document;
        let layer = extruded
            .composition()
            .layers
            .iter()
            .find(|l| l.id == id)
            .unwrap();
        let original = aetherflow_headless::text3d::geometry(&extruded, layer).unwrap();
        let mut changed = draft.clone();
        changed.content = "AB".into();
        changed.size = 80.;
        let edited = update_layer_text(&extruded, &id, &changed, &dir, 0).unwrap();
        let layer = edited
            .composition()
            .layers
            .iter()
            .find(|l| l.id == id)
            .unwrap();
        assert_eq!(layer.extrusion, Some(Default::default()));
        let geometry = aetherflow_headless::text3d::geometry(&edited, layer).unwrap();
        assert!(original.mesh != geometry.mesh);
        let unselected = edited
            .composition()
            .layers
            .iter()
            .find(|l| l.id == copy)
            .unwrap();
        assert!(
            aetherflow_headless::text3d::geometry(&edited, unselected)
                .unwrap()
                .mesh
                == original.mesh
        );

        assert_eq!(
            aetherflow_headless::text::source(&edited, layer.source.as_ref().unwrap())
                .unwrap()
                .content,
            "AB"
        );
        let restored = Document::parse(&edited.serialize().unwrap()).unwrap();
        assert!(
            render::at_frame(&edited, 0).unwrap().pixels
                == render::at_frame(&restored, 0).unwrap().pixels
        );
        let mut invalid = changed;
        invalid.stroke_width = 2.;
        assert!(update_layer_text(&edited, &id, &invalid, &dir, 0).is_err());
    }
    #[test]
    fn extruded_text_edit_opens_font_content_without_flat_overlay() {
        let mut s = studio();
        s.save_text(&TextDraft {
            content: "3D".into(),
            ..Default::default()
        })
        .unwrap();
        s.apply(vec![Command::TextExtrusion {
            layer: s.selected.clone(),
            value: Some(Default::default()),
        }]);
        assert!(s.layer().unwrap().extrusion.is_some());
        s.begin_live_text();
        assert!(s.authoring.font_open);
        assert!(s.authoring.live_layer.is_none());
    }
}
