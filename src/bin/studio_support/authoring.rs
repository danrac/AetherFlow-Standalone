use super::*;
use aetherflow_headless::document::Track;
use std::collections::BTreeSet;

pub use aetherflow_headless::text::TextSource as TextDraft;
#[derive(Default)]
pub struct State {
    pub nodes: node_editor::State,
    pub selected_keys: BTreeSet<key_selection::KeyId>,
    pub key_context: Option<(u64, String)>,
    pub graph_scrub: bool,
    pub tangent_drag: Option<graph_tangents::Drag>,
    pub work_drag: Option<(i64, i64, u8)>,
    pub scale_drag: Option<(Layer, [f64; 2], egui::Pos2)>,
    pub graph: bool,
    pub graph_plot: Option<Rect>,
    pub graph_property: String,
    pub graph_axis: usize,
    pub graph_drag: Option<(String, Track, usize)>,
    pub text: Option<TextDraft>,
    pub live_layer: Option<String>,
    pub live_focus: bool,
    pub live_session: u64,
    pub font_open: bool,
    pub fonts: Vec<super::font_panel::FontChoice>,
    pub fonts_loaded: bool,
    pub font_search: String,
    pub text_error: String,
}
fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
pub(super) fn outlined_text(draft: &TextDraft, width: u32, height: u32) -> Result<String, String> {
    if draft.content.trim().is_empty() {
        return Ok(format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"{}\"/>",
            draft.size.ceil().max(1.)
        ));
    }
    if draft.content.len() > 16384 {
        return Err("Enter 1–16,384 bytes of text".into());
    }
    let mut options = resvg::usvg::Options::default();
    options.fontdb_mut().load_font_data(
        std::fs::read(&draft.font).map_err(|e| format!("Choose a readable font: {e}"))?,
    );
    let detected_family = options
        .fontdb
        .faces()
        .next()
        .and_then(|f| f.families.first())
        .map(|(name, _)| name.clone())
        .ok_or("No usable font in this file")?;
    let family = if draft.family.is_empty() {
        detected_family
    } else {
        draft.family.clone()
    };
    let x = match draft.alignment.as_str() {
        "middle" => width as f64 / 2.,
        "end" => width as f64,
        _ => 0.,
    };
    let mut svg=format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\"><g font-family=\"{}\" font-size=\"{}\" letter-spacing=\"{}\" fill=\"#{:02x}{:02x}{:02x}\" fill-opacity=\"{}\" text-anchor=\"{}\">",xml(&family),draft.size,draft.spacing,draft.color[0],draft.color[1],draft.color[2],draft.color[3] as f64/255.,draft.alignment);
    for (i, line) in draft.content.lines().enumerate() {
        svg.push_str(&format!(
            "<text x=\"{x}\" y=\"{}\">{}</text>",
            draft.size * (1. + i as f64 * 1.2),
            xml(line)
        ));
    }
    svg.push_str("</g></svg>");
    svg = svg.replacen(
        "<g ",
        &format!(
            "<g font-weight=\"{}\" font-style=\"{}\" ",
            draft.weight,
            xml(&draft.font_style)
        ),
        1,
    );
    svg=svg.replacen("<g ",&format!("<g stroke=\"#{:02x}{:02x}{:02x}\" stroke-opacity=\"{}\" stroke-width=\"{}\" paint-order=\"stroke fill\" ",draft.stroke[0],draft.stroke[1],draft.stroke[2],draft.stroke[3] as f64/255.,draft.stroke_width),1);
    let tree =
        resvg::usvg::Tree::from_data_nested(svg.as_bytes(), &options).map_err(|e| e.to_string())?;
    let bounds = tree.root().abs_stroke_bounding_box();
    let w = bounds.width().ceil().max(1.);
    let h = bounds.height().ceil().max(1.);
    if w > 1920. || h > 1080. {
        return Err(
            "Text bounds exceed the current 1920 × 1080 source limit; reduce size or wrap the text"
                .into(),
        );
    }
    let outlined = tree.to_string(&resvg::usvg::WriteOptions::default());
    let start = outlined.find('>').ok_or("Invalid SVG")? + 1;
    let end = outlined.rfind("</svg>").ok_or("Invalid SVG")?;
    Ok(format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"{} {} {w} {h}\">{}</svg>",bounds.x(),bounds.y(),&outlined[start..end]))
}
pub(super) fn build_text(
    original: &Document,
    draft: &TextDraft,
    directory: &std::path::Path,
    frame: i64,
) -> Result<(Document, String, Option<String>), String> {
    let mut doc = original.clone();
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
        .unwrap_or_else(|| editor::unique_layer_id(&doc));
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
    editor::feature(&mut doc, "live-text.v1");
    editor::feature(&mut doc, "project-items.v1");
    editor::feature(&mut doc, "media-sources.v1");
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
        let Some(layer) = self.layer() else {
            ui.label("Select an animated layer");
            return;
        };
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
        let component = |v: &serde_json::Value| {
            v.as_f64()
                .or_else(|| v.get(axis).and_then(|v| v.as_f64()))
                .unwrap_or(0.)
        };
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
        let pad = ((max - min) * 0.15).max(0.1);
        let low = min - pad;
        let high = max + pad;
        let frames = editor::timeline_frames(doc).unwrap_or(1).max(2);
        let (view_start, view_span) = self.timeline_view(doc);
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
        let (tangent_preview, tangent_busy) =
            self.graph_tangents(ui, &layer, &track, plot, [low, high]);
        if ui.input(|i| i.pointer.primary_pressed()) && !tangent_busy && response.contains_pointer()
        {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                if let Some(key) = track.keys.iter().find(|k| {
                    to_screen(
                        k.time.seconds() * doc.composition().fps.seconds(),
                        component(&k.value),
                    )
                    .distance(pos)
                        < 10.
                }) {
                    self.select_key(
                        &layer.id,
                        &track.property,
                        key.time,
                        ui.input(|i| i.modifiers),
                    );
                } else {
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
        let mut preview = layer.clone();
        *preview
            .tracks
            .iter_mut()
            .find(|t| t.property == track.property)
            .unwrap() = tangent_preview;
        let mut preview_selection = self.authoring.selected_keys.clone();
        if response.drag_started() && !tangent_busy && !self.authoring.graph_scrub {
            if let Some(pos) = ui.input(|i| i.pointer.press_origin()) {
                if let Some((index, _)) = track.keys.iter().enumerate().find(|(_, k)| {
                    to_screen(
                        k.time.seconds() * doc.composition().fps.seconds(),
                        component(&k.value),
                    )
                    .distance(pos)
                        < 10.
                }) {
                    self.authoring.graph_drag = Some((layer.id.clone(), track.clone(), index));
                }
            }
        }
        if let Some((id, original, index)) = self
            .authoring
            .graph_drag
            .clone()
            .filter(|(id, t, _)| id == &layer.id && t.property == track.property)
        {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                let frame = (view_start + ((pos.x - plot.left()) / plot.width()) as f64 * view_span)
                    .round() as i64;
                let value = low + ((plot.bottom() - pos.y) / plot.height()) as f64 * (high - low);
                let delta = frame
                    - (original.keys[index].time.seconds() * doc.composition().fps.seconds())
                        .round() as i64;
                let amount = value - component(&original.keys[index].value);
                if let Ok((candidate, selection)) = key_selection::moved_keys(
                    doc,
                    &self.authoring.selected_keys,
                    delta,
                    Some((&track.property, axis, amount)),
                ) {
                    preview_selection = selection;
                    preview = candidate
                        .composition()
                        .layers
                        .iter()
                        .find(|l| l.id == id)
                        .unwrap()
                        .clone();
                }
                if response.drag_stopped() {
                    self.authoring.graph_drag = None;
                    self.shift_selected_keys(delta, Some((&track.property, axis, amount)));
                }
            }
        }

        if ui.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused) {
            self.authoring.graph_drag = None;
        }
        let points: Vec<_> = (0..=150)
            .filter_map(|i| {
                let frame = view_start + view_span * i as f64 / 150.;
                let time = Time::new(
                    (frame / doc.composition().fps.seconds() * 1e6).round() as i64,
                    1000000,
                )
                .ok()?;
                evaluate::value(&preview, &track.property, time)
                    .ok()
                    .map(|v| to_screen(frame, component(&v)))
            })
            .collect();
        ui.painter().with_clip_rect(plot).add(egui::Shape::line(
            points,
            egui::Stroke::new(1.5, Color32::from_rgb(171, 149, 235)),
        ));
        for key in &preview
            .tracks
            .iter()
            .find(|t| t.property == track.property)
            .unwrap()
            .keys
        {
            ui.painter().with_clip_rect(plot).circle_filled(
                to_screen(
                    key.time.seconds() * doc.composition().fps.seconds(),
                    component(&key.value),
                ),
                4.,
                if preview_selection.contains(&key_selection::key_id(
                    &layer.id,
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
        if response.clicked() && !tangent_busy {
            if let Some(pos) = response.interact_pointer_pos() {
                self.frame = (view_start as f32
                    + ((pos.x - plot.left()) / plot.width()) * view_span as f32)
                    .round()
                    .clamp(0., (frames - 1) as f32) as i64;
                self.playing = false;
            }
        }
        self.graph_controls(ui, &layer);
    }
}
fn precompose(doc: &Document, ids: &BTreeSet<String>) -> Result<(String, Command), String> {
    let parent = doc.composition();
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
        editor::instance(&next, &source).map_err(|e| e.to_string())?
    else {
        unreachable!()
    };
    let order = &mut document.composition_mut().layer_order;
    order.retain(|item| item != &id);
    order.insert(indices[0], id.clone());
    document.validate().map_err(|e| e.to_string())?;
    Ok((id, Command::ReplaceDocument { document }))
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
