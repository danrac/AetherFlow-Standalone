use super::*;
#[path = "language_ui.rs"]
mod inference;
use aetherflow_headless::captions::{self, Published, Track};
#[derive(Default)]
pub struct State {
    pub open: bool,
    inference: inference::State,
    context: Option<(u64, u64, String)>,
    source: String,
    style: authoring::TextDraft,
    replace_manual: bool,
    layout: captions::Layout,
}
pub(super) fn publish(
    original: &Document,
    track: &Track,
    directory: &std::path::Path,
    replace_manual: bool,
) -> Result<Document, String> {
    captions::validate(track)?;
    if track.cues.is_empty() && track.published.is_empty() {
        return Err("Import or enter captions first".into());
    }
    let duration = original.composition().duration;
    if track.cues.iter().any(|c| {
        Time::new(c.end_ms as i64, 1000)
            .unwrap()
            .compare(duration)
            .is_gt()
    }) {
        return Err("Caption range exceeds composition duration; extend the composition or edit the cue times".into());
    }
    for saved in track.published.values() {
        let layer = original
            .composition()
            .layers
            .iter()
            .find(|l| l.id == saved.layer.id);
        let asset = original.assets.iter().find(|a| a.id == saved.asset.id);
        let text = original
            .extensions
            .get(aetherflow_headless::text::EXT)
            .and_then(|v| v.get(&saved.asset.id));
        let same_asset = asset.is_some_and(|asset| {
            let mut current = asset.clone();
            let mut expected = saved.asset.clone();
            current.path = None;
            expected.path = None;
            current == expected
                && aetherflow_headless::media::fingerprint(asset)
                    .is_ok_and(|hash| hash == saved.fingerprint)
        });
        if !replace_manual
            && (layer != Some(&saved.layer) || !same_asset || text != Some(&saved.text))
        {
            return Err(format!(
                "Published caption '{}' was edited or removed. Enable Replace manual edits to rebuild it.",
                saved.layer.name
            ));
        }
    }
    let mut doc = original.clone();
    let mut next = track.clone();
    next.published.clear();
    let removed: std::collections::BTreeSet<_> = track
        .published
        .iter()
        .filter(|(id, _)| !track.cues.iter().any(|c| &c.id == *id))
        .map(|(_, p)| p.layer.id.clone())
        .collect();
    doc.composition_mut()
        .layers
        .retain(|l| !removed.contains(&l.id));
    doc.composition_mut()
        .layer_order
        .retain(|id| !removed.contains(id));
    for cue in &track.cues {
        let mut draft = track.style.clone();
        draft.source = None;
        draft.set_content(track.layout.text(&cue.text));
        let existing = track
            .published
            .get(&cue.id)
            .map(|p| p.layer.id.clone())
            .filter(|id| doc.composition().layers.iter().any(|l| &l.id == id));
        let id = if let Some(id) = existing {
            doc = font_panel::update_layer_text(&doc, &id, &draft, directory, 0)?;
            id
        } else {
            let (built, _, id) = authoring::build_text(&doc, &draft, directory, 0)?;
            doc = built;
            id.ok_or("Caption layer creation failed")?
        };
        let source = doc
            .composition()
            .layers
            .iter()
            .find(|l| l.id == id)
            .and_then(|l| l.source.clone())
            .ok_or("Caption source missing")?;
        let asset = doc
            .assets
            .iter()
            .find(|a| a.id == source)
            .ok_or("Caption asset missing")?
            .clone();
        let width = doc.composition().width as f64;
        let height = doc.composition().height as f64;
        if asset.size[0] > width * (1. - 2. * track.layout.horizontal_margin)
            || asset.size[1] > height * (1. - 2. * track.layout.vertical_margin)
        {
            return Err(format!(
                "Caption {} exceeds its safe area. Wrap the text, reduce font size, or reduce margins.",
                cue.id
            ));
        }
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == id)
            .unwrap();
        layer.name = format!(
            "Caption · {}",
            cue.text
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(50)
                .collect::<String>()
        );
        layer.size = asset.size;
        layer.position = [
            (width - asset.size[0]) * 0.5 + layer.transform.anchor[0],
            height * (1. - track.layout.vertical_margin) - asset.size[1]
                + layer.transform.anchor[1],
        ];
        layer.timing = Some(aetherflow_headless::document::LayerTiming {
            start: Time::new(0, 1).unwrap(),
            in_point: Time::new(cue.start_ms as i64, 1000).unwrap(),
            out_point: Time::new(cue.end_ms as i64, 1000).unwrap(),
        });
        let layer = layer.clone();
        let text = doc
            .extensions
            .get(aetherflow_headless::text::EXT)
            .and_then(|v| v.get(&source))
            .ok_or("Caption text metadata missing")?
            .clone();
        next.published.insert(
            cue.id.clone(),
            Published {
                fingerprint: aetherflow_headless::media::fingerprint(&asset)
                    .map_err(|e| e.to_string())?,
                layer,
                asset,
                text,
            },
        );
    }
    captions::store(&mut doc, &next)?;
    doc.validate().map_err(|e| e.to_string())?;
    Ok(doc)
}
impl Studio {
    pub(super) fn active_story_caption_approval(
        &self,
        composition: &str,
    ) -> Option<&super::creative_assistant::ApprovedArtifact> {
        self.creative_assistant.contexts.iter().find_map(|context| {
            context.bookmark.as_ref().filter(|bookmark| {
                bookmark.composition_id == composition && bookmark.story.is_some()
            })
        })
    }

    fn export_saved_srt(
        &self,
        snapshot: &aetherflow_headless::session::Snapshot,
        track: &Track,
    ) -> Result<Option<std::path::PathBuf>, String> {
        use aetherflow_headless::agents::story_captions;
        let composition = snapshot.document.composition();
        let current = || {
            !self.inspector_field_dirty
                && self.session.session_id() == snapshot.session_id
                && self.session.revision() == snapshot.revision
                && self.session.document().composition().id == composition.id
        };
        if !current() {
            return Err("Finish the current edit and reopen the export for the active composition.".into());
        }
        let srt = if let Some(approval) = self.active_story_caption_approval(&composition.id) {
            let story = approval.story.as_ref().ok_or("The saved story approval is missing.")?;
            approval.composition(&snapshot.document)
                .ok_or("The active cut changed since approval. Restore or approve the current cut before exporting.")?;
            if !track.cues.is_empty() && !story.cues.is_empty() {
                return Err("This cut has both approved story captions and a separate saved caption track. Review the two sets before exporting a sidecar.".into());
            }
            if story.cues.is_empty() && !track.cues.is_empty() && !story_captions::has_native_layers(composition) {
                captions::srt(&track.cues)
            } else {
                story_captions::approved_srt(&snapshot.document, &story.cues)?
            }
        } else {
            if story_captions::has_native_layers(composition) {
                return Err("Open the conversation with the approved cut before exporting its captions.".into());
            }
            if track.cues.is_empty() {
                return Err("No saved captions to export.".into());
            }
            captions::srt(&track.cues)
        };
        let Some(path) = self.file_dialog()
            .add_filter("Subtitles", &["srt"])
            .set_file_name("captions.srt")
            .save_file()
        else {
            return Ok(None);
        };
        if !current() {
            return Err("The active composition changed. Review it before exporting again.".into());
        }
        if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("srt")) {
            return Err("Choose a filename ending in .srt.".into());
        }
        storage::atomic_write_new(&path, srt.as_bytes())
            .map_err(|error| format!("Choose an unused SRT filename. {error}"))?;
        Ok(Some(path))
    }

    pub(super) fn captions_ui(&mut self, ctx: &egui::Context) {
        self.poll_caption_language(ctx);
        if !self.captions.open {
            return;
        }
        let mut open = true;
        egui::Window::new("Captions").open(&mut open).vscroll(true).default_width(580.).show(ctx,|ui|{
            let snap=self.session.snapshot();let mut track=match captions::read(&snap.document){Ok(t)=>t,Err(e)=>{ui.label(e);return;}};
            let context=(snap.session_id,snap.revision,snap.document.composition().id.clone());
            if self.captions.context.as_ref()!=Some(&context){self.captions.context=Some(context);self.captions.source=captions::srt(&track.cues);self.captions.style=track.style.clone();self.captions.layout=track.layout.clone();self.captions.replace_manual=false;}
            self.caption_language_controls(ui,&track);
            let composition = snap.document.composition();
            let approval = self.active_story_caption_approval(&composition.id)
                .and_then(|bookmark| bookmark.story.as_ref());
            let story_caption_count = approval.map_or(0, |story| story.cues.len());
            let has_story_layers = aetherflow_headless::agents::story_captions::has_native_layers(composition);
            if story_caption_count > 0 || has_story_layers {
                ui.small("Approved story captions are editable on the timeline. Export saved SRT uses the active cut’s verified cues.");
            }
            ui.label(format!("{} · {} saved track cues", composition.name, track.cues.len()));
            ui.small("Plain-text SRT · composition-relative timing · up to 64 non-overlapping cues");
            if ui.button("Import SRT…").clicked(){if let Some(path)=self.file_dialog().add_filter("Subtitles",&["srt"]).pick_file(){
                let result=(||->Result<Vec<captions::Cue>,String>{use std::io::Read;let mut text=String::new();std::fs::File::open(path).map_err(|e|e.to_string())?.take(1_048_577).read_to_string(&mut text).map_err(|e|e.to_string())?;captions::parse_srt(&text)})();
                match result{Ok(cues)=>{inference::archive(&mut track);track.language.clear();track.cues=cues;let mut doc=snap.document.clone();match captions::store(&mut doc,&track){Ok(())=>self.replace_project(doc),Err(e)=>self.status=e}},Err(e)=>self.status=e}
            }}
            ui.add(egui::TextEdit::multiline(&mut self.captions.source).code_editor().desired_rows(12).desired_width(f32::INFINITY));
            ui.collapsing("Caption style",|ui|{let mut style=self.captions.style.clone();self.font_fields(ui,&mut style);self.captions.style=style;});
            ui.collapsing("Caption layout", |ui| {
                let layout = &mut self.captions.layout;
                icons::property_row(ui, "Wrap columns (0 = manual)", |ui| { ui.add(icons::Number::new(&mut layout.wrap_columns).range(0..=120)); });
                icons::property_row(ui, "Line-count warning", |ui| { ui.add(icons::Number::new(&mut layout.max_lines).range(1..=8)); });
                icons::property_row(ui, "Horizontal safe margin", |ui| { ui.add(icons::Number::new(&mut layout.horizontal_margin).range(0.0..=0.4).speed(0.01)); });
                icons::property_row(ui, "Vertical safe margin", |ui| { ui.add(icons::Number::new(&mut layout.vertical_margin).range(0.0..=0.4).speed(0.01)); });
                icons::property_row(ui, "Reading-speed warning (characters/s)", |ui| { ui.add(icons::Number::new(&mut layout.max_characters_per_second).range(1.0..=100.0)); });
                ui.small("Margins are fractions of composition size (0.1 = 10%). Wrapping uses word boundaries and preserves manual line breaks; long words are not split. Source transcript and SRT stay unchanged.");
                if let Ok(cues) = captions::parse_srt(&self.captions.source) {
                    for cue in cues { for warning in layout.warnings(&cue) { ui.colored_label(egui::Color32::YELLOW, warning); } }
                }
            });
            ui.checkbox(&mut self.captions.replace_manual,"Replace manual edits to previously published captions");
            ui.horizontal(|ui|{
                let save=ui.button("Save caption edits").clicked();let publish_now=ui.button("Publish / Update text layers").clicked();
                if save || publish_now {match if self.captions.source.trim().is_empty(){Ok(vec![])}else{captions::parse_srt(&self.captions.source)}{
                    Ok(cues)=>{track.cues=cues;track.style=self.captions.style.clone();track.layout=self.captions.layout.clone();
                        let result=if publish_now {publish(&snap.document,&track,&aetherflow_headless::media::media_directory(&self.path),self.captions.replace_manual)}else{let mut doc=snap.document.clone();captions::store(&mut doc,&track).map(|_|doc)};
                        match result{Ok(doc)=>self.replace_project(doc),Err(e)=>self.status=e}
                    },Err(e)=>self.status=e}
                }
                if ui.add_enabled(
                    !track.cues.is_empty() || story_caption_count > 0 || has_story_layers,
                    egui::Button::new("Export saved SRT…"),
                ).clicked() {
                    match self.export_saved_srt(&snap, &track) {
                        Ok(Some(path)) => self.status = format!("Caption sidecar exported to {}", path.display()),
                        Ok(None) => {}
                        Err(error) => self.status = error,
                    }
                }
            });
            ui.small("Publishing is one undoable edit. Existing keys and manual changes are protected by default. Font panel edits stay available after publication. Language analysis is offline and requires the separate language package.");
            ui.label(&self.status);
        });
        self.captions.open = open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caption_publish_updates_without_duplicates_preserves_manual_edits_and_renders() {
        let dir = std::env::temp_dir().join(format!("caption-publication-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        doc.composition_mut().width = 320;
        doc.composition_mut().height = 180;
        let mut track=Track{cues:captions::parse_srt("1\n00:00:00,500 --> 00:00:01,000\nFirst caption\n\n2\n00:00:01,500 --> 00:00:02,000\nSecond caption\n").unwrap(),..Default::default()};
        track.style.size = 20.;
        track.layout.wrap_columns = 8;
        track.layout.horizontal_margin = 0.1;
        track.layout.vertical_margin = 0.2;
        let original = doc.clone();
        captions::store(&mut doc, &track).unwrap();
        let first = publish(&doc, &track, &dir, false).unwrap();
        let saved = captions::read(&first).unwrap();
        let ids: Vec<_> = saved
            .published
            .values()
            .map(|p| p.layer.id.clone())
            .collect();
        assert_eq!(ids.len(), 2);
        assert_eq!(
            first.composition().layers.len(),
            original.composition().layers.len() + 2
        );
        let p = &saved.published["cue-1"].layer;
        assert_eq!(saved.layout, track.layout);
        assert_eq!(saved.cues[0].text, "First caption");
        assert_eq!(
            aetherflow_headless::text::source(&first, &saved.published["cue-1"].asset.id)
                .unwrap()
                .content,
            "First\ncaption"
        );
        assert!(p.position[0] - p.transform.anchor[0] >= 32.);
        assert!((p.position[1] - p.transform.anchor[1] + p.size[1] - 144.).abs() < 0.001);
        let mut overflow = track.clone();
        overflow.style.size = 160.;
        assert!(publish(&doc, &overflow, &dir, false).is_err());
        assert_eq!(
            p.timing.as_ref().unwrap().in_point,
            Time::new(1, 2).unwrap()
        );
        let first_image = render::at_frame(&first, 12).unwrap();
        let original_image = render::at_frame(&original, 12).unwrap();
        assert_ne!(first_image.pixels, original_image.pixels);
        assert_eq!(
            render::at_frame(&first, 0).unwrap().pixels,
            render::at_frame(&original, 0).unwrap().pixels
        );
        assert_eq!(
            render::at_frame(&first, 24).unwrap().pixels,
            render::at_frame(&original, 24).unwrap().pixels,
            "right-open cue end"
        );
        let mut correction = saved;
        correction.cues[0].text = "Corrected words".into();
        let updated = publish(&first, &correction, &dir, false).unwrap();
        assert_eq!(
            updated.composition().layers.len(),
            first.composition().layers.len()
        );
        let updated_track = captions::read(&updated).unwrap();
        assert_eq!(
            updated_track
                .published
                .values()
                .map(|p| p.layer.id.clone())
                .collect::<Vec<_>>(),
            ids
        );
        assert!(aetherflow_headless::text::source(
            &updated,
            &updated_track.published["cue-1"].asset.id
        )
        .unwrap()
        .content
        .contains("Corrected"));
        let reopened = Document::parse(&serde_json::to_vec(&updated).unwrap()).unwrap();
        assert_eq!(
            render::at_frame(&updated, 12).unwrap().pixels,
            render::at_frame(&reopened, 12).unwrap().pixels
        );
        let mut moved = updated.clone();
        for saved in updated_track.published.values() {
            let item = moved
                .assets
                .iter_mut()
                .find(|a| a.id == saved.asset.id)
                .unwrap();
            let destination = dir.join(format!("moved-{}.svg", item.id));
            std::fs::copy(item.path.as_ref().unwrap(), &destination).unwrap();
            item.path = Some(destination.display().to_string());
        }
        assert!(
            publish(&moved, &updated_track, &dir, false).is_ok(),
            "collecting media preserves ownership"
        );
        let mut edited = updated.clone();
        edited
            .composition_mut()
            .layers
            .iter_mut()
            .find(|l| l.id == ids[0])
            .unwrap()
            .position[0] += 20.;
        assert!(publish(&edited, &updated_track, &dir, false)
            .unwrap_err()
            .contains("edited or removed"));
        assert!(publish(&edited, &updated_track, &dir, true).is_ok());
        let mut session = aetherflow_headless::session::Session::new(first.clone()).unwrap();
        session
            .apply(
                session.revision(),
                &[Command::ReplaceDocument { document: updated }],
            )
            .unwrap();
        session.undo(session.revision()).unwrap();
        assert_eq!(session.snapshot().document, first);
        let mut overlong = correction;
        overlong.cues[1].end_ms = 86_400_000;
        assert!(publish(&doc, &overlong, &dir, false).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    #[test]
    fn captions_window_publishes_through_live_editor() {
        let root = std::env::temp_dir().join(format!("caption-ui-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let (tx, _) = mpsc::sync_channel(1);
        let (_, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, root.clone());
        let ctx = egui::Context::default();
        studio.dispatch("captions", &ctx);
        let draw = |s: &mut Studio, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900., 800.),
                    )),
                    events,
                    ..Default::default()
                },
                |_| s.captions_ui(&ctx),
            );
            output.textures_delta.clear();
            output
        };
        draw(&mut studio, vec![]);
        let before = studio.session.snapshot();
        studio.captions.source = "1\n00:00:00,000 --> 00:00:01,000\nLive editor caption\n".into();
        studio.captions.layout.wrap_columns = 12;
        studio.captions.layout.horizontal_margin = 0.1;
        let output = draw(&mut studio, vec![]);
        let point = output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "Publish / Update text layers" => {
                    Some(t.pos + egui::vec2(5., 5.))
                }
                _ => None,
            })
            .unwrap();
        for pressed in [true, false] {
            draw(
                &mut studio,
                vec![
                    egui::Event::PointerMoved(point),
                    egui::Event::PointerButton {
                        pos: point,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert_eq!(
            studio.session.revision(),
            before.revision + 1,
            "{}",
            studio.status
        );
        assert_eq!(
            captions::read(&studio.session.snapshot().document)
                .unwrap()
                .published
                .len(),
            1
        );
        studio.session.undo(studio.session.revision()).unwrap();
        assert_eq!(studio.session.snapshot().document, before.document);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[ignore = "explicit reusable caption demo generator"]
    fn generate_caption_demo() {
        let dir = std::env::current_dir()
            .unwrap()
            .join("out/prototype/caption-layout");
        std::fs::create_dir_all(&dir).unwrap();
        let mut doc = editor::blank();
        editor::materialize_sources(&mut doc).unwrap();
        doc.composition_mut().width = 640;
        doc.composition_mut().height = 360;
        let track = Track {
            layout: captions::Layout {
                wrap_columns: 20,
                horizontal_margin: 0.1,
                ..Default::default()
            },
            style: aetherflow_headless::text::TextSource {
                size: 32.,
                alignment: "middle".into(),
                ..Default::default()
            },
            cues: captions::parse_srt(include_str!("../../../examples/captions.srt")).unwrap(),
            ..Default::default()
        };
        let doc = publish(&doc, &track, &dir, false).unwrap();
        let mut bytes = aetherflow_headless::storage::PROJECT_MAGIC.to_vec();
        bytes.extend(serde_json::to_vec_pretty(&doc).unwrap());
        std::fs::write(dir.join("captions.afp"), bytes).unwrap();
        let im = render::at_frame(&doc, 60).unwrap();
        image::save_buffer(
            dir.join("captions.png"),
            &render::rgba8(&im),
            im.width,
            im.height,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
}
