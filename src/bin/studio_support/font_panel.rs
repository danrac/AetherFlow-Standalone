use super::*;
use authoring::TextDraft;
use unicode_segmentation::UnicodeSegmentation;
use egui::text::{CCursor, CCursorRange};

fn inline_range(a: usize, b: usize) -> CCursorRange {
    CCursorRange::two(CCursor::new(a), CCursor::new(b))
}

fn snap_cursor(stops: &[usize], index: usize) -> usize {
    stops.iter().copied().min_by_key(|i| i.abs_diff(index)).unwrap_or(0)
}

fn line_edges(text: &str, index: usize) -> (usize, usize) {
    let chars: Vec<_> = text.chars().collect();
    let index = index.min(chars.len());
    let start = chars[..index].iter().rposition(|c| *c == '\n').map_or(0, |i| i+1);
    let end = chars[index..].iter().position(|c| *c == '\n').map_or(chars.len(), |i| index+i);
    (start,end)
}

fn word_edge(text: &str, index: usize, right: bool) -> usize {
    let bytes: Vec<_> = text.char_indices().map(|(index,_)|index).chain(std::iter::once(text.len())).collect();
    let count = bytes.len().saturating_sub(1);
    let mut words = text.unicode_word_indices().filter_map(|(byte,word)| {
        let start = bytes.binary_search(&byte).ok()?;
        Some((start, bytes.binary_search(&(byte+word.len())).ok()?))
    });
    if right { words.find(|(_,end)| *end > index).map_or(count, |(_,end)|end) }
    else { words.take_while(|(start,_)| *start < index).last().map_or(0, |(start,_)|start) }
}

fn inline_key_supported(key: egui::Key, mods: egui::Modifiers) -> bool {
    use egui::Key::*;
    match key {
        ArrowLeft | ArrowRight | ArrowUp | ArrowDown | Home | End => true,
        A => mods.command && !mods.alt && !mods.shift,
        Period | Comma => mods.alt && !mods.ctrl,
        Backspace | Delete => !mods.alt && !mods.command && !mods.ctrl,
        _ => false,
    }
}

/// Capture native typography keys before egui's hidden editing widget sees
/// them. On macOS the logical punctuation can become a symbol; use its actual
/// physical key and suppress only the immediately associated Text event.
fn take_inline_keys(events:&mut Vec<egui::Event>)->Vec<(egui::Key,egui::Modifiers)>{
    use egui::Key::*;
    let mut keys=Vec::new();
    let mut suppress_symbol=false;
    events.retain(|event|{
        if let egui::Event::Key{key,physical_key,modifiers,pressed:true,..}=event{
            suppress_symbol=false;
            let actual=if modifiers.alt && !modifiers.ctrl {
                physical_key.filter(|key|matches!(key,Period|Comma)).unwrap_or(*key)
            }else{*key};
            if inline_key_supported(actual,*modifiers){
                suppress_symbol=modifiers.alt&&matches!(actual,Period|Comma);
                keys.push((actual,*modifiers));
                return false;
            }
        } else if suppress_symbol {
            // A following Text event belongs to this consumed physical key.
            // Any subsequent pressed key clears the marker; Paste and IME
            // events are never removed.
            if matches!(event,egui::Event::Text(_)){suppress_symbol=false;return false;}
            if !matches!(event,egui::Event::Key{pressed:false,..}){suppress_symbol=false;}
        }
        true
    });
    keys
}

/// Use the actual outlined font's line positions, never the invisible egui
/// fallback font's wrapped rows. Keep selection anchor and preferred x.
fn apply_inline_key(
    draft: &mut TextDraft,
    carets: &[aetherflow_headless::text::EditCaret],
    range: &mut CCursorRange,
    key: egui::Key,
    mods: egui::Modifiers,
) -> Result<bool, String> {
    use egui::Key::*;
    let stops = aetherflow_headless::text::grapheme_boundaries(&draft.content);
    let end = *stops.last().unwrap_or(&0);
    let active = snap_cursor(&stops, range.primary.index.0);
    let anchor = snap_cursor(&stops, range.secondary.index.0);
    let lo = active.min(anchor);
    let hi = active.max(anchor);
    if key == A && mods.command && !mods.alt && !mods.shift {
        *range = inline_range(0,end);
        return Ok(false);
    }
    if mods.alt && !mods.ctrl {
        let units=if mods.shift || mods.command {10.} else {1.};
        return match key {
            ArrowLeft | ArrowRight => {
                // One source pixel (ten when coarse), represented in the
                // existing em-relative pair storage. Global tracking is px.
                let delta=units/draft.size.max(1.);
                aetherflow_headless::text::adjust_inline_spacing(draft, carets, lo, hi,
                    if key == ArrowRight { delta } else { -delta })
            }
            ArrowUp | ArrowDown => {
                let delta=units;
                let old = draft.line_step();
                let value = (old + if key == ArrowDown { delta } else { -delta }).clamp(1.,1080.);
                let changed = draft.leading != Some(value);
                draft.leading = Some(value);
                Ok(changed)
            }
            Period | Comma => {
                let before=draft.size;
                draft.size=(before+if key==Period{units}else{-units}).clamp(1.,512.);
                Ok(before!=draft.size)
            }
            _ => Ok(false),
        };
    }
    if matches!(key, Backspace | Delete) {
        let (start, stop) = if lo != hi { (lo, hi) }
        else if key == Backspace {
            (stops.iter().copied().take_while(|j| *j < active).last().unwrap_or(0),active)
        } else {
            (active,stops.iter().copied().find(|j| *j > active).unwrap_or(end))
        };
        if start == stop {return Ok(false);}
        let byte = |at| draft.content.char_indices().nth(at).map_or(draft.content.len(),|(i,_)|i);
        let from = byte(start);
        let to = byte(stop);
        let mut next = draft.content.clone();
        next.replace_range(from..to,"");
        draft.set_content(next);
        *range = inline_range(start,start);
        return Ok(true);
    }
    let right = matches!(key, ArrowRight | ArrowDown | End);
    let (line_start,line_end) = line_edges(&draft.content, active);
    let horizontal = matches!(key, ArrowLeft|ArrowRight);
    let by_word = horizontal && mods.ctrl && !mods.command;
    let line_edge = horizontal && mods.command;
    let mut preferred = None;
    let destination = if matches!(key, Home|End) {
        if mods.command || mods.ctrl { if right {end} else {0} }
        else if right {line_end} else {line_start}
    } else if by_word {
        word_edge(&draft.content,active,right)
    } else if line_edge {
        if right {line_end} else {line_start}
    } else if horizontal && !mods.shift && lo != hi {
        if right {hi} else {lo}
    } else if key == ArrowRight {
        stops.iter().copied().find(|j| *j > active).unwrap_or(end)
    } else if key == ArrowLeft {
        stops.iter().copied().take_while(|j| *j < active).last().unwrap_or(0)
    } else if mods.command {
        if right {end} else {0}
    } else {
        let Some(caret) = carets.get(active) else {return Ok(false);};
        let target = if right {caret.line.checked_add(1)} else {caret.line.checked_sub(1)};
        let x = range.h_pos.unwrap_or(caret.x);
        preferred = Some(x);
        target.and_then(|line| stops.iter().copied().filter(|j| carets.get(*j).is_some_and(|c|c.line==line))
            .min_by(|a,b| (carets[*a].x-x).abs().total_cmp(&(carets[*b].x-x).abs())))
            .unwrap_or(if right {end} else {0})
    };
    let destination = snap_cursor(&stops,destination);
    *range = inline_range(if mods.shift {anchor} else {destination},destination);
    range.h_pos = preferred;
    Ok(false)
}
#[derive(Clone)]
pub struct FontChoice {
    pub label: String,
    pub family: String,
    pub path: String,
    pub weight: u16,
    pub style: String,
}
pub(super) fn system_fonts() -> Vec<FontChoice> {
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
fn text_style_icon(ui:&mut egui::Ui,active:&mut bool,glyph:egui::RichText,label:&str,detail:&str)->egui::Response{
    let response=ui.add_sized([30.,24.],egui::Button::selectable(*active,glyph).frame_when_inactive(true));
    if response.clicked(){*active=!*active;}
    response.widget_info(||egui::WidgetInfo::selected(egui::WidgetType::Checkbox,ui.is_enabled(),*active,label));
    response.on_hover_text(format!("{label} · {detail}"))
}
fn font_synthesis_buttons(ui:&mut egui::Ui,style:&mut aetherflow_headless::text::TextSynthesis)->[egui::Response;3]{
    ui.horizontal_wrapped(|ui|{
        [
            text_style_icon(ui,&mut style.all_caps,egui::RichText::new("AA").strong(),"All Caps","Display uppercase without changing typed text"),
            text_style_icon(ui,&mut style.faux_bold,egui::RichText::new("B").strong(),"Faux Bold","Expand this font's real outline"),
            text_style_icon(ui,&mut style.faux_italic,egui::RichText::new("I").italics(),"Faux Italic","Slant this font's real outline"),
        ]
    }).inner
}
// Font panel uses the existing property-row sizing, with distinct panels for
// character formatting and paragraph alignment. No fabricated box/justify UI.
fn typography_card(
    ui:&mut egui::Ui,name:&str,body:impl FnOnce(&mut egui::Ui),
)->Rect{
    let stroke=egui::Stroke::new(1.,ui.visuals().widgets.noninteractive.bg_stroke.color);
    let frame=egui::Frame::new().stroke(stroke).corner_radius(4.).inner_margin(egui::Margin::same(8));
    frame.show(ui,|ui|{
        ui.set_min_width(ui.available_width().max(0.));
        ui.spacing_mut().item_spacing=egui::vec2(5.,4.);
        ui.label(egui::RichText::new(name).size(11.).strong());
        ui.add_space(3.);
        body(ui);
    }).response.rect
}

fn assign_font(draft:&mut TextDraft,choice:&FontChoice){
    draft.font=choice.path.clone();
    draft.family=choice.family.clone();
    draft.weight=choice.weight;
    draft.font_style=choice.style.clone();
}

fn current_font_family(draft:&TextDraft,fonts:&[FontChoice])->String{
    if !draft.family.is_empty(){return draft.family.clone();}
    fonts.iter().find(|f|f.path==draft.font&&f.weight==draft.weight&&f.style==draft.font_style)
        .or_else(||fonts.iter().find(|f|f.path==draft.font))
        .map(|f|f.family.clone()).unwrap_or_else(||PathBuf::from(&draft.font).file_stem().unwrap_or_default().to_string_lossy().into_owned())
}

fn paragraph_align_icon(ui:&mut egui::Ui,value:&mut String,id:&str,label:&str)->egui::Response{
    let response=ui.add_sized([30.,24.],egui::Button::selectable(value==id,"").frame_when_inactive(true));
    if response.clicked(){*value=id.into();}
    response.widget_info(||egui::WidgetInfo::selected(egui::WidgetType::RadioButton,ui.is_enabled(),value==id,label));
    let color=ui.style().interact(&response).fg_stroke.color;
    let center=response.rect.center();
    for (i,w) in [16.,10.,14.,8.].into_iter().enumerate(){
        let left=match id{"start"=>center.x-8.,"end"=>center.x+8.-w,_=>center.x-w*0.5};
        let y=center.y+(i as f32-1.5)*3.5;
        ui.painter().line_segment([egui::pos2(left,y),egui::pos2(left+w,y)],egui::Stroke::new(1.3,color));
    }
    response.on_hover_text(label)
}
fn paragraph_align_buttons(ui:&mut egui::Ui,alignment:&mut String)->[egui::Response;3]{
    ui.horizontal_wrapped(|ui|{
        [
            paragraph_align_icon(ui,alignment,"start","Align Left"),
            paragraph_align_icon(ui,alignment,"middle","Align Center"),
            paragraph_align_icon(ui,alignment,"end","Align Right"),
        ]
    }).inner
}
impl Studio {
    pub(super) fn font_library_controls(&mut self,ui:&mut egui::Ui){
        ui.strong("Font Library");
        ui.small("Install fonts with Font Book. Refresh updates AetherFlow's available families.");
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
                self.authoring.fonts_loaded = true;
            }
        });
    }

    pub(super) fn font_fields(&mut self, ui: &mut egui::Ui, draft: &mut TextDraft) -> bool {
        if !self.authoring.fonts_loaded {
            self.authoring.fonts=system_fonts();
            self.authoring.fonts_loaded=true;
        }
        let before=draft.clone();
        let character=typography_card(ui,"CHARACTER",|ui|{
            let family=current_font_family(draft,&self.authoring.fonts);
            // Full-width genuine family/style selectors stay inside a narrow
            // panel; a long installed label truncates, with full name on hover.
            ui.label("Family");
            let response=egui::ComboBox::from_id_salt("text_font_family")
                .width(ui.available_width().max(24.))
                .truncate()
                .selected_text(&family)
                .show_ui(ui,|ui|{
                    ui.text_edit_singleline(&mut self.authoring.font_search);
                    egui::ScrollArea::vertical().max_height(240.).show(ui,|ui|{
                        let filter=self.authoring.font_search.to_lowercase();
                        let families:std::collections::BTreeSet<_>=self.authoring.fonts.iter().map(|f|f.family.as_str()).collect();
                        for name in families.into_iter().filter(|name|name.to_lowercase().contains(&filter)){
                            if ui.selectable_label(family==name,name).clicked(){
                                if let Some(next)=self.authoring.fonts.iter().filter(|f|f.family==name)
                                    .min_by_key(|f|(f.style!=draft.font_style,f.weight.abs_diff(draft.weight))){
                                    assign_font(draft,next);
                                }
                                ui.close();
                            }
                        }
                    });
                });
            response.response.on_hover_text(&family);
            let family=current_font_family(draft,&self.authoring.fonts);
            let current=self.authoring.fonts.iter().find(|f|f.family==family&&f.path==draft.font&&f.weight==draft.weight&&f.style==draft.font_style);
            let label=current.map(|font|font.label.clone()).unwrap_or_else(||format!("{} · {}",draft.weight,draft.font_style));
            ui.label("Style");
            let response=egui::ComboBox::from_id_salt("text_font_style")
                .width(ui.available_width().max(24.))
                .truncate()
                .selected_text(&label)
                .show_ui(ui,|ui|{
                    egui::ScrollArea::vertical().max_height(240.).show(ui,|ui|{
                        for face in self.authoring.fonts.iter().filter(|f|f.family==family){
                            let chosen=draft.font==face.path&&draft.weight==face.weight&&draft.font_style==face.style;
                            if ui.selectable_label(chosen,&face.label).clicked(){assign_font(draft,face);ui.close();}
                        }
                    });
                });
            response.response.on_hover_text(label);
            let synthesis_buttons=font_synthesis_buttons(ui,&mut draft.synthesis);
            // Keep an inline character selection alive when the artist
            // presses a synthesis switch in a different panel. The viewer
            // may run before or after this panel in the current UI frame.
            let clipped=synthesis_buttons.map(|button|button.rect.intersect(ui.clip_rect()));
            let frame=ui.ctx().cumulative_frame_nr();
            ui.data_mut(|d| {
                let key=egui::Id::new("inline-synthesis-buttons");
                let mut regions=d.get_temp::<(u64,Vec<Rect>)>(key)
                    .filter(|(n,_)|*n==frame).map(|(_,r)|r).unwrap_or_default();
                regions.extend(clipped.into_iter().filter(|r|r.is_positive()));
                d.insert_temp(key,(frame,regions));
            });
            icons::property_row(ui,"Size",|ui|{ui.add(icons::Number::new(&mut draft.size).range(1.0..=512.).suffix(" px"));});
            icons::property_row(ui,"Tracking",|ui|{ui.add(icons::Number::new(&mut draft.spacing).range(-30.0..=100.).speed(0.1).suffix(" px"));});
            // Keep leading mode and value inside the card at small widths.
            // A separate line avoids the narrow value-column overflow of
            // putting both Auto and the value into one horizontal row.
            icons::property_row(ui,"Auto leading",|ui|{
                let mut automatic=draft.leading.is_none();
                if ui.checkbox(&mut automatic,"").on_hover_text("Automatic baseline spacing").changed(){
                    draft.leading=if automatic{None}else{Some(draft.size*1.2)};
                }
            });
            icons::property_row(ui,"Leading",|ui|{
                if let Some(leading)=&mut draft.leading{ui.add(icons::Number::new(leading).range(1.0..=1080.).speed(0.5).suffix(" px"));}
                else{ui.label(format!("{:.1} px",draft.line_step()));}
            });
            if !draft.gap_adjustments.is_empty(){
                ui.small(format!("{} manual character gap(s)",draft.gap_adjustments.len()));
            }
            icons::property_row(ui,"Fill",|ui|{ui.color_edit_button_srgba_unmultiplied(&mut draft.color);});
            icons::property_row(ui,"Stroke",|ui|{ui.color_edit_button_srgba_unmultiplied(&mut draft.stroke);});
            icons::property_row(ui,"Stroke width",|ui|{ui.add(icons::Number::new(&mut draft.stroke_width).range(0.0..=100.).speed(0.1).suffix(" px"));});
        });
        ui.add_space(6.);
        let paragraph=typography_card(ui,"PARAGRAPH",|ui|{
            let buttons=paragraph_align_buttons(ui,&mut draft.alignment);
            #[cfg(test)]
            ui.data_mut(|d|d.insert_temp(egui::Id::new("font-alignment-rects"),buttons.map(|button|button.rect)));
            #[cfg(not(test))]
            let _=buttons;
        });
        #[cfg(test)]
        ui.data_mut(|d|d.insert_temp(egui::Id::new("font-section-rects"),(character,paragraph)));
        #[cfg(not(test))]
        let _=(character,paragraph);
        before!=*draft
    }
    pub(super) fn begin_live_text(&mut self) {
        self.begin_live_text_at(None);
    }

    pub(super) fn begin_live_text_at(&mut self, point: Option<egui::Pos2>) {
        let doc = self.session.snapshot().document;
        let Some(layer) = self.layer() else {
            self.status = "Select a text layer in the active Composition or Timeline".into();
            return;
        };
        let Some(mut draft) = layer
            .source
            .as_ref()
            .and_then(|id| aetherflow_headless::text::source(&doc, id))
        else {
            self.status = "Select a text layer".into();
            return;
        };
        use aetherflow_headless::text_animation as ta;
        if ta::expression_enabled(&layer) {
            self.reveal_source_expression(&layer.id);
            self.authoring.text = None;
            self.authoring.live_layer = None;
            self.playing = false;
            self.status = "Source Text is generated by an expression. Edit or disable its expression.".into();
            return;
        }
        if ta::tracked(&layer) {
            draft=match ta::edit_draft(&doc,&layer,self.time()){Ok(v)=>v,Err(e)=>{self.status=e.to_string();return;}};
        }
        self.ux.prefs.hidden_panels.remove("Composition");
        self.alpha.item_view = false;
        self.ux.viewer_focus = "Timeline".into();
        if layer.scene_3d && layer.extrusion.is_some() {
            self.ux.prefs.hidden_panels.remove("Properties");
            self.authoring.text = None;
            self.authoring.live_layer = None;
            self.playing = false;
            self.status = "Edit extruded Source Text in Layer Properties".into();
            return;
        }
        // Flat inline text uses the authored Composition camera, not any
        // of the independent 3D editor-camera quadrants.
        self.authoring.views.enabled = false;
        self.authoring.text = Some(draft);
        self.authoring.live_layer = Some(layer.id);
        self.authoring.live_focus = true;
        self.authoring.live_caret_point = point;
        self.authoring.live_session = self.session.snapshot().session_id;
        self.authoring.live_text_frame = self.frame;
        self.authoring.live_history_revision = self.session.revision();
        self.authoring.live_history_edits = 0;
        self.authoring.live_history_redos = 0;
        self.authoring.text_error.clear();
        self.playing = false;
        self.status = "Editing text in Composition · Escape or Ctrl+Enter to finish".into();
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
            if old.synthesis.all_caps!=new.synthesis.all_caps{draft.synthesis.all_caps=new.synthesis.all_caps;}
            if old.synthesis.faux_bold!=new.synthesis.faux_bold{draft.synthesis.faux_bold=new.synthesis.faux_bold;}
            if old.synthesis.faux_italic!=new.synthesis.faux_italic{draft.synthesis.faux_italic=new.synthesis.faux_italic;}
            if old.size != new.size {
                draft.size = new.size;
            }
            if old.spacing != new.spacing {
                draft.spacing = new.spacing;
            }
            if old.leading != new.leading {
                draft.leading = new.leading;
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
        let revision = self.session.revision();
        self.replace_project(doc);
        if self.session.revision()==revision {
            return Err(self.status.clone());
        }
        // Font switches change the whole layer, not the selected character
        // run. Retain the logical cursor and reload only the committed draft.
        // This also honours copy-on-write source IDs and animated Source Text.
        if let Some(live)=self.authoring.live_layer.clone(){
            let snapshot=self.session.snapshot();
            if self.authoring.live_session==snapshot.session_id {
                if let Some(layer)=snapshot.document.composition().layers.iter().find(|l|l.id==live) {
                    use aetherflow_headless::text_animation as ta;
                    let latest=if ta::tracked(layer) {
                        ta::edit_draft(&snapshot.document,layer,self.time()).ok()
                    } else {
                        layer.source.as_ref().and_then(|source|aetherflow_headless::text::source(&snapshot.document,source))
                    };
                    if let Some(latest)=latest {
                        self.authoring.text=Some(latest);
                        self.authoring.live_history_revision=self.session.revision();
                        self.authoring.live_history_edits+=1;
                        self.authoring.live_history_redos=0;
                    }
                }
            }
        }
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
            ui.weak("Select a text layer.");
            return;
        };
        if drafts.len()==1 {ui.weak("Selected text layer");}
        else {
            ui.small(format!("{} selected text layers",drafts.len()));
            ui.weak("Changed formatting applies to all selected text.");
        }
        ui.add_space(4.);
        let old = draft.clone();
        if self.font_fields(ui, &mut draft) {
            let synthesis_changed=old.synthesis!=draft.synthesis;
            match self.apply_text_selection(&old, &draft) {
                Err(e)=>self.status=e,
                Ok(()) if synthesis_changed=>{
                    // Preserve the character range; hand keyboard ownership
                    // straight back to the existing inline editor.
                    if let Some(live)=self.authoring.live_layer.as_ref() {
                        let id=egui::Id::new(("live-type",self.authoring.live_session,live));
                        ui.memory_mut(|memory|memory.request_focus(id));
                        ui.ctx().request_repaint();
                    }
                }
                Ok(())=>{}
            }
        }
        // Character baselines are single-layer style, not uniform formatting
        // applied to all selected layers or an edit to animated text keys.
        if ids.len()==1 {
            let id=ids.iter().next().unwrap().clone();
            let current=self.session.snapshot().document;
            let Some(layer)=current.composition().layers.iter().find(|l|l.id==id)else{return;};
            if layer.scene_3d||layer.extrusion.is_some(){return;}
            let Some(style)=layer.source.as_deref().and_then(|id|aetherflow_headless::text::source(&current,id))else{return;};
            let valid=style.baseline_indices();if valid.is_empty(){return;}
            let choice_key=ui.id().with(("baseline-character",self.session.session_id(),id.as_str()));
            let mut selected=ui.data_mut(|d|d.get_temp::<usize>(choice_key)).filter(|i|valid.contains(i)).unwrap_or(*valid.iter().next().unwrap());
            let character_label=|n:usize|format!("{} · {}",n+1,style.content.chars().nth(n).unwrap_or(' '));
            ui.add_space(6.);
            ui.label("Character baseline");
            let combo=egui::ComboBox::from_id_salt(choice_key).selected_text(character_label(selected)).show_ui(ui,|ui|{
                egui::ScrollArea::vertical().max_height(180.).show(ui,|ui|{for n in &valid{
                    let response=ui.selectable_value(&mut selected,*n,character_label(*n));
                    #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new(("text-baseline-option",*n)),response.rect));
                    #[cfg(not(test))]let _=response;
                }});
            });
            #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("text-baseline-combo"),combo.response.rect));
            #[cfg(not(test))]let _=combo;
            ui.data_mut(|d|d.insert_temp(choice_key,selected));
            let mut offset=style.baseline_offsets.get(&selected).copied().unwrap_or(0.);
            let mut changed=false;
            icons::property_row(ui,"Baseline",|ui|{
                let response=ui.add(icons::Number::new(&mut offset).range(-512.0..=512.).speed(0.5).suffix(" px")).on_hover_text("Positive raises only this character; other glyphs retain their position");
                #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("text-baseline-value"),response.rect));
                changed=response.changed();
            });
            let reset=ui.small_button("Reset character baseline");
            #[cfg(test)]ui.data_mut(|d|d.insert_temp(egui::Id::new("text-baseline-reset"),reset.rect));
            if reset.clicked(){offset=0.;changed=true;}
            if changed {
                let result=(||->Result<(),String>{
                    if !self.flush_fields(){return Err("Finish the current property edit first".into());}
                    let native=self.session.snapshot().document;
                    let layer=native.composition().layers.iter().find(|l|l.id==id).ok_or("Text layer missing")?;
                    let current=layer.source.as_deref().and_then(|a|aetherflow_headless::text::source(&native,a)).ok_or("Text source missing")?;
                    let mut offsets=current.baseline_offsets.clone();if offset==0.{offsets.remove(&selected);}else{offsets.insert(selected,offset);}
                    let directory=aetherflow_headless::media::media_directory(&self.path);std::fs::create_dir_all(&directory).map_err(|e|e.to_string())?;
                    let directory=directory.canonicalize().map_err(|e|e.to_string())?;
                    let font=std::path::PathBuf::from(&current.font).canonicalize().map_err(|e|e.to_string())?;
                    let resources=aetherflow_headless::creative::Resources::new(&directory,std::collections::BTreeMap::from([("current-font".into(),font)])).map_err(|e|e.to_string())?;
                    let commands=aetherflow_headless::creative::commands(&native,&native.composition().id,aetherflow_headless::creative::Operation::TextBaselines{layer:id.clone(),offsets},&resources).map_err(|e|e.to_string())?;
                    self.apply(commands);Ok(())
                })();if let Err(e)=result{self.status=e;}
            }
        }
    }
    /// Extruded text remains editable in Layer Properties, not the typography
    /// panel. Dynamic Source Text tracks are still explicitly 2D-only.
    pub(super) fn extruded_text_content_controls(&mut self,ui:&mut egui::Ui,doc:&Document,layer:&Layer){
        let Some(mut draft)=layer.source.as_deref().and_then(|id|aetherflow_headless::text::source(doc,id))else{return;};
        if layer.extrusion.is_none() || !layer.scene_3d{return;}
        ui.label("Source Text");
        let before=draft.content.clone();
        if ui.add(egui::TextEdit::multiline(&mut draft.content).desired_rows(2)).changed(){
            draft.remap_gaps(&before);
            match update_layer_text(doc,&layer.id,&draft,
                &aetherflow_headless::media::media_directory(&self.path),self.frame){
                Ok(next)=>self.replace_project(next),Err(e)=>self.status=e,
            }
        }
        ui.small("Static extruded text · animated Source Text currently supports 2D text");
    }
    pub(super) fn source_text_controls(&mut self,ui:&mut egui::Ui,doc:&Document,layer:&Layer) {
        use aetherflow_headless::text_animation as ta;
        let time=self.time();
        ui.separator();
        ui.horizontal(|ui|{ui.strong("Source Text");self.transform_key_controls(ui,layer,ta::PROPERTY);});
        self.source_text_value_controls(ui,doc,layer);
        let reveal=self.authoring.source_expression_reveal.as_deref()==Some(layer.id.as_str());
        egui::CollapsingHeader::new("Source Text Expression").id_salt(("source-text-expression-section",&layer.id))
            .default_open(layer.expressions.contains_key(ta::PROPERTY)).open(reveal.then_some(true)).show(ui,|ui|{
                self.source_expression_controls(ui,doc,layer);
            });
    }
    pub(super) fn source_text_value_controls(&mut self,ui:&mut egui::Ui,doc:&Document,layer:&Layer){
        use aetherflow_headless::text_animation as ta;
        let time=self.time();
        if ta::expression_enabled(layer){
            ui.colored_label(Color32::from_rgb(237,162,105),"Expression generated · disable to edit literal text");
            match ta::evaluated_at(doc,layer,time){Ok(v)=>{ui.label(v);},Err(e)=>{ui.small(e.to_string());}}
            return;
        }
        ui.small("Hold keys · string changes are discrete");
        let authored=match ta::authored_at(doc,layer,time){Ok(v)=>v,Err(e)=>{ui.label(e.to_string());return;}};
        let key=ui.id().with(("source-text-key-draft",self.session.session_id(),self.session.revision(),layer.id.as_str(),time.num,time.den));
        let mut draft=ui.data_mut(|d|d.get_temp::<String>(key)).unwrap_or(authored);
        let edit=ui.add(egui::TextEdit::multiline(&mut draft).desired_rows(2).hint_text("Source Text at playhead"));
        #[cfg(test)]
        ui.data_mut(|d|d.insert_temp(egui::Id::new("source-text-test-editor"),edit.rect));
        #[cfg(not(test))]
        let _=edit;
        ui.data_mut(|d|d.insert_temp(key,draft.clone()));
        let set=ui.button("Set Source Text Key");
        #[cfg(test)]
        ui.data_mut(|d|d.insert_temp(egui::Id::new("source-text-test-set"),set.rect));
        if set.clicked(){
            match ta::key_command(doc,layer,time,&draft){Ok(command)=>self.apply(vec![command]),Err(e)=>self.status=e.to_string()}
        }
    }
    pub(super) fn reveal_source_expression(&mut self,id:&str){
        self.authoring.source_expression_reveal=Some(id.into());
        self.ux.prefs.hidden_panels.remove("Timeline");
        self.ux.hover_panel="Timeline".into();
        self.expanded_layers.insert(id.into());
        self.authoring.graph=false;
    }
    pub(super) fn source_expression_controls(&mut self,ui:&mut egui::Ui,doc:&Document,layer:&Layer){
            use aetherflow_headless::{text_animation as ta,expressions};
            let time=self.time();
            let active=layer.expressions.get(ta::PROPERTY);
            if active.is_some_and(|v|v.enabled){ui.colored_label(Color32::from_rgb(237,162,105),"Expression-generated text · Disable to edit literal keys");}
            let key=ui.id().with(("text-expression-draft",self.session.session_id(),self.session.revision(),layer.id.as_str()));
            let mut source=ui.data_mut(|d|d.get_temp::<String>(key)).unwrap_or_else(||active.map(|e|e.source.clone()).unwrap_or_else(||"value".into()));
            super::expressions_ui::text_expression_library(ui,&mut source);
            ui.add(egui::TextEdit::multiline(&mut source).desired_rows(3));
            ui.data_mut(|d|d.insert_temp(key,source.clone()));
            let valid=expressions::validate_text_source(&source);
            if let Err(e)=&valid{ui.small(e.to_string());}
            if let Ok(result)=ta::evaluated_at(doc,layer,time){ui.label(format!("Current output: {result}"));}
            else{ui.label("Current expression cannot evaluate at this time");}
            ui.horizontal(|ui|{
                if ui.add_enabled(valid.is_ok(),egui::Button::new("Apply Expression")).clicked(){
                    self.apply(vec![Command::Expression{layer:layer.id.clone(),property:ta::PROPERTY.into(),value:Some(expressions::Expression{version:2,enabled:true,source:source.clone()})}]);
                }
                if let Some(active)=active {
                    if ui.button(if active.enabled{"Disable"}else{"Enable"}).clicked(){
                        let mut value=active.clone();value.enabled=!value.enabled;
                        self.apply(vec![Command::Expression{layer:layer.id.clone(),property:ta::PROPERTY.into(),value:Some(value)}]);
                    }
                    if ui.button("Remove").clicked(){self.apply(vec![Command::Expression{layer:layer.id.clone(),property:ta::PROPERTY.into(),value:None}]);}
                }
            });
    }
    pub(super) fn live_text_overlay(
        &mut self,
        ui: &mut egui::Ui,
        doc: &Document,
        canvas: Rect,
        scale: f32,
    ) {
        if self.authoring.live_session != self.session.session_id() {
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
        use aetherflow_headless::text_animation as ta;
        let keyed=ta::tracked(layer);
        if ta::expression_enabled(layer) || (keyed && self.authoring.live_text_frame!=self.frame) {
            self.authoring.live_layer=None;
            self.authoring.text=None;
            self.status="Source Text edit ended because the playhead or expression changed".into();
            return;
        }
        if layer.scene_3d && layer.extrusion.is_some() {
            self.authoring.live_layer = None;
            self.authoring.text = None;
            self.ux.prefs.hidden_panels.remove("Properties");
            return;
        }
        let Some(mut draft) = self.authoring.text.take() else {
            return;
        };
        let Ok(mut transform) = parenting::world(doc, layer, self.time()) else {
            self.authoring.live_layer = None;
            return;
        };
        if keyed {
            match ta::layout_at(doc,layer,self.time()) {
                Ok((origin,_))=>transform=parenting::multiply(transform,[1.,0.,0.,1.,origin[0],origin[1]]),
                Err(e)=>{self.status=e.to_string();self.authoring.live_layer=None;return;}
            }
        }
        let clip = canvas.intersect(ui.clip_rect());
        if !clip.is_positive() {
            self.authoring.text = Some(draft);
            return;
        }
        let to_screen = |x: f32, y: f32| {
            let at = parenting::point(transform, [x as f64, y as f64]);
            canvas.min + egui::vec2(at[0] as f32, at[1] as f32) * scale
        };
        let vertical_scale = transform[2].hypot(transform[3]) as f32;
        let font_size = (draft.size as f32 * scale * vertical_scale).clamp(8., 240.);
        let id_salt = egui::Id::new(("live-type", self.authoring.live_session, &id));
        let ime_key = id_salt.with("native-ime-active");
        let was_composing = !self.authoring.live_focus && ui.data(|data|data.get_temp::<bool>(ime_key).unwrap_or(false));
        let incoming_ime = ui.input(|input| input.events.iter().any(|event|matches!(event,egui::Event::Ime(_))));
        let keyboard_done = !was_composing && !incoming_ime && ui.input_mut(|input| {
            input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                || input.consume_key(egui::Modifiers::CTRL, egui::Key::Enter)
                || input.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)
        });
        if keyboard_done {
            ui.memory_mut(|memory| memory.surrender_focus(id_salt));
            ui.data_mut(|data| {
                data.remove::<InlineCaretCache>(id_salt.with("native-caret-cache"));
                data.remove::<bool>(ime_key);
            });
            self.authoring.live_layer = None;
            return;
        }

        let opening = self.authoring.live_focus;
        let caret_point = self.authoring.live_caret_point.take();
        let hit_key=id_salt.with("native-text-hit");
        let previous_hit=ui.data(|data|data.get_temp::<Rect>(hit_key));
        let frame=ui.ctx().cumulative_frame_nr();
        let synthesis_pointer=ui.input(|input|input.pointer.interact_pos())
            .is_some_and(|point| ui.data(|data| {
                data.get_temp::<(u64,Vec<Rect>)>(egui::Id::new("inline-synthesis-buttons"))
                    .is_some_and(|(n,rects)|frame.saturating_sub(n)<=1 && rects.iter().any(|r|r.contains(point)))
            }));
        let pointer_outside=!opening && !synthesis_pointer && ui.input(|input|
            input.pointer.primary_pressed()&&input.pointer.interact_pos().is_some_and(|point|
                previous_hit.is_some_and(|hit|!hit.contains(point))));
        // egui can surrender an ephemeral Area's keyboard focus during
        // layout or window activation. That is not an artist's exit command.
        // Restore the explicit inline owner before processing text events,
        // unless a real outside pointer press or dialog is taking authority.
        if !opening && !pointer_outside && !synthesis_pointer && !self.dialog_open()
            && ui.input(|input|input.focused)
            && !ui.memory(|memory|memory.has_focus(id_salt)) {
            ui.memory_mut(|memory|memory.request_focus(id_salt));
        }
        // Reject stale text drafts after any independent project revision.
        if self.authoring.live_history_revision != self.session.revision() {
            if let Some(latest) = if keyed {ta::edit_draft(doc,layer,self.time()).ok()} else {layer.source.as_ref().and_then(|source| aetherflow_headless::text::source(doc,source))} {
                draft = latest;
            }
            self.authoring.live_history_edits = 0;
            self.authoring.live_history_redos = 0;
            self.authoring.live_history_revision = self.session.revision();
        }
        let ime_active = was_composing;
        let (contains_ime, next_ime) = ui.input(|input| {
            let mut active = ime_active;
            let mut contains = false;
            for event in &input.events {
                if let egui::Event::Ime(ime) = event {
                    contains = true;
                    match ime {
                        egui::ImeEvent::Preedit {text,..} => active = !text.is_empty(),
                        egui::ImeEvent::Commit(_) => active = false,
                        _ => (),
                    }
                }
            }
            (contains,active)
        });
        ui.data_mut(|data|data.insert_temp(ime_key,next_ime));
        // Undo content and typography in the same project history. Do not
        // traverse unrelated timeline edits while composition text is focused.
        if !opening && ui.memory(|memory|memory.has_focus(id_salt)) && !ime_active && !contains_ime {
            let history = ui.input_mut(|input| {
                let mut operations = vec![];
                input.events.retain(|event| {
                    if let egui::Event::Key{key:egui::Key::Z,modifiers,pressed:true,..} = event {
                        if modifiers.command && !modifiers.alt {
                            operations.push(modifiers.shift);
                            return false;
                        }
                    }
                    true
                });
                operations
            });
            for redo in history {
                if (redo && self.authoring.live_history_redos == 0)
                    || (!redo && self.authoring.live_history_edits == 0) { continue; }
                let revision = self.session.revision();
                self.history(redo);
                if self.session.revision() != revision {
                    let snapshot = self.session.snapshot();
                    if let Some(latest) = snapshot.document.composition().layers.iter().find(|l|l.id==id).and_then(|l|
                        if keyed {ta::edit_draft(&snapshot.document,l,self.time()).ok()}
                        else {l.source.as_ref().and_then(|source|aetherflow_headless::text::source(&snapshot.document,source))}) {
                        draft = latest;
                    }
                    if redo {
                        self.authoring.live_history_redos -= 1;
                        self.authoring.live_history_edits += 1;
                    } else {
                        self.authoring.live_history_edits -= 1;
                        self.authoring.live_history_redos += 1;
                    }
                    self.authoring.live_history_revision = self.session.revision();
                }
            }
        }
        let original_draft = draft.clone();
        let input_at=Instant::now();
        let revision_before=self.session.revision();
        let mut caret_ms=0.;
        let mut native_keys=0usize;
        let mut build_timing=authoring::TextBuildTiming::default();
        let mut publish_ms=0.;
        let mut commit_ms=0.;
        let mut keyboard_changed = false;
        if !opening && ui.memory(|memory|memory.has_focus(id_salt)) && !ime_active && !contains_ime {
            let keys=ui.input_mut(|input|take_inline_keys(&mut input.events));
            if !keys.is_empty() {
                let mut state = egui::text_edit::TextEditState::load(ui.ctx(),id_salt).unwrap_or_default();
                let mut range = state.cursor.char_range().unwrap_or_else(||inline_range(draft.content.chars().count(),draft.content.chars().count()));
                for (key,modifiers) in keys {
                    native_keys+=1;
                    let start=Instant::now();
                    let carets = inline_carets(ui,doc,id_salt,&draft);
                    caret_ms+=start.elapsed().as_secs_f64()*1000.;
                    match apply_inline_key(&mut draft,&carets,&mut range,key,modifiers) {
                        Ok(changed) => keyboard_changed |= changed,
                        Err(error) => self.status = error,
                    }
                }
                state.cursor.set_char_range(Some(range));
                state.store(ui.ctx(),id_salt);
            }
        }
        let pre_widget_content = draft.content.clone();
        let start=Instant::now();
        let carets = inline_carets(ui, doc, id_salt, &draft);
        caret_ms+=start.elapsed().as_secs_f64()*1000.;
        let graphemes = aetherflow_headless::text::grapheme_boundaries(&draft.content);
        let nearest = |point: egui::Pos2| -> Option<egui::text::CCursor> {
            carets
                .iter()
                .enumerate()
                .filter(|(index,_)| graphemes.binary_search(index).is_ok())
                .min_by(|(_, a), (_, b)| {
                    let dist = |c: &aetherflow_headless::text::EditCaret| {
                        let p = to_screen(c.x+(c.top_dx+c.bottom_dx)*0.5, (c.top + c.bottom) * 0.5);
                        (p.x - point.x).powi(2) + 2. * (p.y - point.y).powi(2)
                    };
                    dist(a).total_cmp(&dist(b))
                })
                .map(|(index, _)| egui::text::CCursor::new(index))
        };
        let mut bounds = egui::Rect::NOTHING;
        for caret in carets.iter() {
            bounds.extend_with(to_screen(caret.x+caret.top_dx, caret.top));
            bounds.extend_with(to_screen(caret.x+caret.bottom_dx, caret.bottom));
        }
        let native_hit = if bounds.is_finite() {
            bounds.expand(5.).intersect(clip)
        } else {
            egui::Rect::from_min_size(to_screen(0., 0.), egui::vec2(font_size, font_size))
                .intersect(clip)
        };
        let pos = to_screen(0., 0.).clamp(clip.min, clip.max - egui::vec2(1., 1.));
        let width = (clip.right() - pos.x).max(1.);
        let mut selected = None;
        let response = egui::Area::new(id_salt.with("area"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .constrain(false)
            .show(ui.ctx(), |ui| {
                // This widget handles keyboard, clipboard, IME and focus only.
                // The existing native composition renders the sole visible title.
                ui.set_opacity(0.);
                ui.set_clip_rect(clip.intersect(ui.clip_rect()));
                ui.set_max_width(width);
                let font = egui::FontId::proportional(font_size);
                let hit_width = (native_hit.right() - pos.x + 5.).max(font_size).min(width);
                let previous_range = egui::text_edit::TextEditState::load(ui.ctx(),id_salt)
                    .and_then(|state|state.cursor.char_range());
                let text_rows=draft.content.split('\n').count().clamp(1,64);
                let mut output = egui::TextEdit::multiline(&mut draft.content)
                    .id(id_salt)
                    .desired_width(hit_width)
                    .desired_rows(text_rows)
                    .lock_focus(true)
                    .margin(egui::Margin::ZERO)
                    .frame(egui::Frame::NONE)
                    .text_color(Color32::TRANSPARENT)
                    .font(font)
                    .show(ui);
                if opening {
                    output.response.request_focus();
                }
                let pointer = if opening {
                    caret_point
                } else if output.response.clicked() || output.response.dragged() {
                    output.response.interact_pointer_pos()
                } else {
                    None
                };
                if let Some(caret) = pointer.and_then(nearest) {
                    let dragging = !opening && output.response.dragged();
                    let extend = !opening && ui.input(|input|input.modifiers.shift);
                    let anchor = ui.data_mut(|data| {
                        let key = id_salt.with("native-drag-anchor");
                        if !dragging || output.response.drag_started() {
                            let start = if extend {previous_range.map_or(caret,|range|range.secondary)} else {caret};
                            data.insert_temp(key, start);
                        }
                        data.get_temp::<egui::text::CCursor>(key).unwrap_or(caret)
                    });
                    output
                        .state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(anchor, caret)));
                    output.state.clone().store(ui.ctx(), id_salt);
                } else if opening {
                    output
                        .state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::one(
                            egui::text::CCursor::new(draft.content.chars().count()),
                        )));
                    output.state.clone().store(ui.ctx(), id_salt);
                }
                selected = output.state.cursor.char_range();
                output.response
            })
            .inner;
        if response.changed() { draft.remap_gaps(&pre_widget_content); }
        let start=Instant::now();
        let carets = inline_carets(ui,doc,id_salt,&draft);
        caret_ms+=start.elapsed().as_secs_f64()*1000.;
        let input_layout_ms=input_at.elapsed().as_secs_f64()*1000.;
        if let Some(range) = selected {
            let pen = ui.painter().with_clip_rect(clip);
            let indices = range.as_sorted_char_range();
            // Draw each authored row independently, including a selected
            // newline. The next row's start is not this row's end caret.
            for (first, last, newline) in inline_selection_rows(&carets, indices.start.0, indices.end.0) {
                let end_x = if newline { last.x + 4. / scale.max(0.01) } else { last.x };
                pen.add(egui::Shape::convex_polygon(
                    vec![
                        to_screen(first.x+first.top_dx, first.top),
                        to_screen(end_x+last.top_dx, last.top),
                        to_screen(end_x+last.bottom_dx, last.bottom),
                        to_screen(first.x+first.bottom_dx, first.bottom),
                    ],
                    Color32::from_rgba_unmultiplied(80, 154, 255, 65),
                    egui::Stroke::NONE,
                ));
            }
            if let Some(caret) = carets.get(range.primary.index.0).or(carets.last()) {
                let (top,bottom)=inline_caret_endpoints(caret,draft.size as f32,scale*vertical_scale);
                pen.line_segment(
                    [to_screen(top[0],top[1]),to_screen(bottom[0],bottom[1])],
                    egui::Stroke::new(1.5, Color32::from_rgb(125, 195, 255)),
                );
            }
        }
        self.authoring.live_focus = false;
        let hit=native_hit.union(response.rect.intersect(clip));
        ui.data_mut(|data|data.insert_temp(hit_key,hit));
        // Only an intentional outside click or explicit keyboard exit ends
        // editing. A transient response.lost_focus() must not eat typing.
        let done=!opening && !synthesis_pointer && ui.input(|input|input.pointer.primary_pressed()
            && input.pointer.interact_pos().is_some_and(|point|!hit.contains(point)));
        let changed = (response.changed() || keyboard_changed) && draft != original_draft;
        if changed {
            let started=Instant::now();
            let snapshot=self.session.snapshot();
            let result=if keyed {
                let current=snapshot.document.composition().layers.iter().find(|l|l.id==id);
                if draft.content==original_draft.content {
                    Err("Source Text keys store characters only; edit shared typography in Font".into())
                }else if let Some(current)=current {
                    ta::key_command(&snapshot.document,current,self.time(),&draft.content)
                        .map(|command|(Some(command),None)).map_err(|e|e.to_string())
                }else{Err("Text instance disappeared".into())}
            }else {
                update_layer_text_timed(&snapshot.document,&id,&draft,
                    &aetherflow_headless::media::media_directory(&self.path),self.frame,&mut build_timing)
                    .map(|next|(None,Some(next)))
            };
            publish_ms=started.elapsed().as_secs_f64()*1000.;
            match result {
                Ok((command,next)) => {
                    let revision = self.session.revision();
                    let started=Instant::now();
                    if let Some(command)=command {
                        self.apply(vec![command]);
                        let snap=self.session.snapshot();
                        if let Some(latest)=snap.document.composition().layers.iter().find(|l|l.id==id).and_then(|l|ta::edit_draft(&snap.document,l,self.time()).ok()){draft=latest;}
                    }else if let Some(next)=next {
                        draft.source=next.composition().layers.iter().find(|l|l.id==id).and_then(|l|l.source.clone());
                        self.replace_project(next);
                    }
                    commit_ms=started.elapsed().as_secs_f64()*1000.;
                    if self.session.revision() != revision {
                        self.edit_started=Some(input_at);
                        self.authoring.live_history_edits += 1;
                        self.authoring.live_history_redos = 0;
                        self.authoring.live_history_revision = self.session.revision();
                        self.authoring.text_error.clear();
                    } else {
                        draft = original_draft.clone();
                        self.authoring.text_error = self.status.clone();
                        restore_inline_selection(ui,id_salt,&draft,selected);
                    }
                }
                Err(e) => {
                    self.authoring.text_error = e;
                    draft = original_draft;
                    restore_inline_selection(ui,id_salt,&draft,selected);
                }
            }
        }
        if native_keys>0 || changed || response.changed() {
            self.profiler.record_text_ui(profiler::TextUiSample{
                session:self.session.session_id(),revision_before,revision_after:self.session.revision(),native_keys,
                changed,caret_ms,input_layout_ms,build:build_timing,publish_ms,commit_ms,
                ui_wall_ms:input_at.elapsed().as_secs_f64()*1000.,presentation_wall_ms:None,
            },input_at);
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
/// Extend the caret to near the font's em height even on short lowercase
/// lines, with a small margin outside glyph ink. Keep the same slant via
/// linear extrapolation in native source space before viewport transforms.
fn inline_caret_endpoints(
    c:&aetherflow_headless::text::EditCaret,em:f32,screen_scale:f32,
)->([f32;2],[f32;2]){
    let ink=(c.bottom-c.top).max(0.01);
    let padding=(1.5/screen_scale.abs().max(0.001)).clamp(em*0.02,em*0.12);
    let extra=(em*0.95-ink).max(0.)*0.5+padding;
    let slope=(c.bottom_dx-c.top_dx)/ink;
    ([c.x+c.top_dx-slope*extra,c.top-extra],
     [c.x+c.bottom_dx+slope*extra,c.bottom+extra])
}

fn restore_inline_selection(ui:&egui::Ui,id:egui::Id,draft:&TextDraft,selected:Option<CCursorRange>) {
    let stops=aetherflow_headless::text::grapheme_boundaries(&draft.content);
    let end=*stops.last().unwrap_or(&0);
    let range=selected.unwrap_or_else(||inline_range(end,end));
    let mut state=egui::text_edit::TextEditState::load(ui.ctx(),id).unwrap_or_default();
    state.cursor.set_char_range(Some(inline_range(snap_cursor(&stops,range.secondary.index.0),snap_cursor(&stops,range.primary.index.0))));
    state.store(ui.ctx(),id);
}

/// The final caret before a newline belongs to the preceding row, while the
/// caret after it starts the next row. Preserve both inclusive end geometry
/// and a selectable newline even on an empty authored row.
fn inline_selection_rows(
    carets: &[aetherflow_headless::text::EditCaret], start: usize, end: usize,
) -> Vec<(aetherflow_headless::text::EditCaret,aetherflow_headless::text::EditCaret,bool)> {
    let mut out=Vec::new();
    let mut i=start;
    let end=end.min(carets.len().saturating_sub(1));
    while i<end {
        let Some(first)=carets.get(i).copied() else { break; };
        let mut j=i;
        while j<end && carets[j+1].line==first.line { j+=1; }
        let newline=j<end;
        out.push((first,carets[j],newline));
        i=if newline { j+1 } else { j };
    }
    out
}

type InlineCaretCache = (
    egui::Id,
    std::sync::Arc<Vec<aetherflow_headless::text::EditCaret>>,
);

fn inline_carets(
    ui: &egui::Ui,
    doc: &Document,
    id: egui::Id,
    draft: &TextDraft,
) -> std::sync::Arc<Vec<aetherflow_headless::text::EditCaret>> {
    let comp = doc.composition();
    let signature = egui::Id::new((
        serde_json::to_string(draft).unwrap_or_default(),
        comp.width,
        comp.height,
    ));
    let key = id.with("native-caret-cache");
    if let Some((old, result)) = ui.data(|data| data.get_temp::<InlineCaretCache>(key)) {
        if old == signature {
            return result;
        }
    }
    let result = std::sync::Arc::new(
        aetherflow_headless::text::edit_carets(draft, comp.width, comp.height).unwrap_or_default(),
    );
    ui.data_mut(|data| data.insert_temp(key, (signature, result.clone())));
    result
}


pub(super) fn update_layer_text(
    doc: &Document,
    id: &str,
    draft: &TextDraft,
    directory: &std::path::Path,
    frame: i64,
) -> Result<Document, String> {
    let mut timing=authoring::TextBuildTiming::default();
    update_layer_text_timed(doc,id,draft,directory,frame,&mut timing)
}
fn update_layer_text_timed(
    doc:&Document,id:&str,draft:&TextDraft,directory:&std::path::Path,frame:i64,
    timing:&mut authoring::TextBuildTiming,
)->Result<Document,String>{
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
    let (mut next, _, _) = authoring::build_text_timed(&base, &draft, directory, frame,timing)?;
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
            (
                "creative_assistant",
                "Creative Assistant",
                self.creative_assistant.open,
            ),
            ("timeline", "Timeline", true),
            ("preview", "Preview", true),
            ("history", "History", self.ux.prefs.history),
            ("composition", "Composition", true),
            ("properties", "Properties", self.show_inspector),
            ("alignment", "Alignment", self.ux.prefs.alignment),
            ("font", "Font", self.authoring.font_open),
            ("shaders", "Shaders", self.shader_open),
            ("profiler", "Profiler", self.profiler.open),
            ("scopes", "Scopes", self.scopes.open),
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
            if key=="scopes" {self.scopes.open=false;self.scopes.stop();}
            if key == "profiler" {
                self.profiler.open = false;
                self.profiler.stop();
            }
            self.ux.panel_regions.remove(&name);
            self.ux.prefs.hidden_panels.insert(name);
        } else {
            self.ux.prefs.hidden_panels.remove(&name);
            match key {
                "project" => self.show_layers = true,
                "creative_assistant" => self.ensure_creative_assistant_dock(),
                "properties" => self.show_inspector = true,
                "alignment" => self.ux.prefs.alignment = true,
                "font" => self.authoring.font_open = true,
                "shaders" => self.shader_open = true,
                "profiler" => self.profiler.open = true,
                "scopes" => self.scopes.open = true,
                "history" => self.ux.prefs.history = true,
                "effects" => self.show_effects_panel(),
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
    fn native_source_text_property_set_key_at_playhead() {
        use aetherflow_headless::text_animation as ta;
        let mut s=studio();
        s.save_text(&TextDraft{content:"9".into(),size:64.,..Default::default()}).unwrap();
        let before=s.session.snapshot().document;
        let ctx=egui::Context::default();
        let draw=|s:&mut Studio,events:Vec<egui::Event>,_modifiers:egui::Modifiers|{
            let mut out=ctx.run_ui(egui::RawInput {
                screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(650.,600.))),
                events,..Default::default()
            },|ui|{
                let doc=s.session.snapshot().document;
                let layer=s.layer().unwrap();
                s.source_text_controls(ui,&doc,&layer);
            });
            out.textures_delta.clear();
        };
        let click=|s:&mut Studio,label:&str|{
            let p=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(label))).unwrap().center();
            for pressed in [true,false]{
                draw(s,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}],egui::Modifiers::NONE);
            }
        };
        draw(&mut s,vec![],egui::Modifiers::NONE);
        click(&mut s,"source-text-test-set");
        let first=s.session.snapshot().document;
        let layer=s.layer().unwrap();
        assert_eq!(layer.tracks.iter().find(|t|t.property==ta::PROPERTY).unwrap().keys.len(),1);
        s.frame=12;draw(&mut s,vec![],egui::Modifiers::NONE);
        click(&mut s,"source-text-test-editor");
        draw(&mut s,vec![egui::Event::Key{key:egui::Key::A,physical_key:Some(egui::Key::A),pressed:true,repeat:false,modifiers:egui::Modifiers::COMMAND}],egui::Modifiers::COMMAND);
        draw(&mut s,vec![egui::Event::Text("10".into())],egui::Modifiers::NONE);
        click(&mut s,"source-text-test-set");
        let edited=s.session.snapshot().document;
        let layer=s.layer().unwrap();
        let track=layer.tracks.iter().find(|t|t.property==ta::PROPERTY).unwrap();
        assert_eq!(track.interpolation,"hold");
        assert_eq!(track.keys.len(),2);
        assert_eq!(ta::authored_at(&edited,&layer,Time::new(0,1).unwrap()).unwrap(),"9");
        assert_eq!(ta::authored_at(&edited,&layer,s.time()).unwrap(),"10");
        assert_eq!(edited.assets,before.assets,"track never rewrites shared source asset");
        s.history(false);assert_eq!(s.session.snapshot().document,first);
        s.history(true);assert_eq!(s.session.snapshot().document,edited);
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
    fn live_text_double_click_route_ignores_hidden_matte_hits() {
        let mut s = studio();
        s.save_text(&TextDraft {
            content: "BLACK ORBIT".into(),
            ..Default::default()
        })
        .unwrap();
        let doc = s.session.snapshot().document;
        let layer = s.layer().unwrap();
        let world = parenting::point(parenting::world(&doc, &layer, s.time()).unwrap(), [0., 0.]);
        let point = [world[0] + 4., world[1] + 4.];
        assert!(s.hit_layer(&doc, &layer, point));
        let mut matte = layer.clone();
        matte.visible = false;
        assert!(!s.hit_layer(&doc, &matte, point));
        s.alpha.item_view = true;
        assert!(s.open_layer_text_inline(&doc, &layer));
        assert!(!s.alpha.item_view);
        assert_eq!(s.authoring.live_layer.as_deref(), Some(layer.id.as_str()));
        assert_eq!(s.authoring.text.as_ref().unwrap().content, "BLACK ORBIT");
    }

    #[cfg(target_os="macos")]
    #[test]
    fn native_source_text_composition_double_click_types_key_independently() {
        use aetherflow_headless::text_animation as ta;
        use egui::Key::*;
        let mut s=studio();
        s.save_text(&TextDraft{content:"9".into(),size:100.,..Default::default()}).unwrap();
        let original=s.layer().unwrap();let id=original.id.clone();
        let doc=s.session.snapshot().document;
        let (other,commands)=editor::duplicate(&doc,&id).unwrap();
        s.apply(commands);
        s.apply(vec![Command::Position{layer:other.clone(),value:[original.position[0]+350.,original.position[1]]}]);
        s.select_layer(&id);
        let snapshot=s.session.snapshot();
        let first=ta::key_command(&snapshot.document,&s.layer().unwrap(),s.time(),"9").unwrap();
        s.apply(vec![first]);
        s.frame=12;
        let snapshot=s.session.snapshot();
        let key=ta::key_command(&snapshot.document,&s.layer().unwrap(),s.time(),"108").unwrap();
        s.apply(vec![key]);
        let before=s.session.snapshot().document;

        let ctx=egui::Context::default();s.show_splash=false;
        s.texture=Some(ctx.load_texture("last completed keyed text render",egui::ColorImage::filled([4,4],Color32::WHITE),Default::default()));
        s.shown=Some((s.session.session_id(),s.session.revision(),s.frame));
        s.preview_composition=Some(s.session.document().composition().id.clone());
        let tick=std::cell::Cell::new(0u32);
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let n=tick.get();tick.set(n+1);
            let mut out=ctx.run_ui(egui::RawInput{
                time:Some(0.03*n as f64),
                screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1200.,800.))),
                events,..Default::default()
            },|ui|{
                let doc=s.session.snapshot().document;
                s.app_shortcuts(ui.ctx());s.composition_contents(ui,&ctx,&doc);
            });
            out.textures_delta.clear();
        };
        draw(&mut s,vec![egui::Event::PointerMoved(egui::pos2(600.,400.))]);
        let rect=s.pointer_trace.last().unwrap()["rect"].as_array().unwrap();
        let r=Rect::from_min_max(egui::pos2(rect[0].as_f64().unwrap() as f32,rect[1].as_f64().unwrap() as f32),egui::pos2(rect[2].as_f64().unwrap() as f32,rect[3].as_f64().unwrap() as f32));
        let layer=s.layer().unwrap();
        let (offset,size)=ta::layout_at(&before,&layer,s.time()).unwrap();
        // Click beyond the old single-glyph bounds; renderer/picking use the actual dynamic layout.
        let local=[offset[0]+size[0]*0.8,offset[1]+size[1]*0.5];
        let world=parenting::point(parenting::world(&before,&layer,s.time()).unwrap(),local);
        assert!(s.hit_layer(&before,&layer,world));
        let scale=r.width()/before.composition().width as f32;
        let point=r.min+egui::vec2(world[0] as f32,world[1] as f32)*scale;
        for pressed in [true,false,true,false]{
            draw(&mut s,vec![egui::Event::PointerMoved(point),egui::Event::PointerButton{pos:point,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);
        }
        assert_eq!(s.authoring.live_layer.as_deref(),Some(id.as_str()));
        assert_eq!(s.authoring.text.as_ref().unwrap().content,"108");
        draw(&mut s,vec![]);
        draw(&mut s,inline_pressed(A,egui::Modifiers::COMMAND));
        draw(&mut s,vec![egui::Event::Text("Cafe\u{301}".into())]);
        let after=s.session.snapshot().document;
        let keyed=after.composition().layers.iter().find(|l|l.id==id).unwrap();
        let alias=after.composition().layers.iter().find(|l|l.id==other).unwrap();
        assert_eq!(ta::authored_at(&after,keyed,s.time()).unwrap(),"Cafe\u{301}");
        let (_,grown)=ta::layout_at(&after,keyed,s.time()).unwrap();
        assert!(grown[0]>size[0],"longer direct animated text edit grows native backing bounds");
        let (_,at_start)=ta::layout_at(&after,keyed,Time::new(0,1).unwrap()).unwrap();
        assert!(at_start[0]<grown[0],"frame scrub recomputes actual keyed text bounds");
        assert_eq!(ta::authored_at(&after,keyed,Time::new(0,1).unwrap()).unwrap(),"9");
        assert_eq!(ta::authored_at(&after,alias,s.time()).unwrap(),"9");
        assert_eq!(before.assets,after.assets);
        assert_eq!(before.extensions.get(aetherflow_headless::text::EXT),after.extensions.get(aetherflow_headless::text::EXT));
        draw(&mut s,inline_pressed(Z,egui::Modifiers::COMMAND));
        assert_eq!(ta::authored_at(&s.session.snapshot().document,&s.layer().unwrap(),s.time()).unwrap(),"108");
        let undone=s.session.shared_document();
        let (_,restored)=ta::layout_at(&undone,&s.layer().unwrap(),s.time()).unwrap();
        assert_eq!(restored,size,"Undo restores exact native selection/backing bounds");
        draw(&mut s,inline_pressed(Z,egui::Modifiers::COMMAND|egui::Modifiers::SHIFT));
        assert_eq!(ta::authored_at(&s.session.snapshot().document,&s.layer().unwrap(),s.time()).unwrap(),"Cafe\u{301}");
        draw(&mut s,inline_pressed(Escape,egui::Modifiers::NONE));
        assert!(s.authoring.live_layer.is_none());
        let reopened=Document::parse(&s.session.snapshot().document.serialize().unwrap()).unwrap();
        assert_eq!(ta::authored_at(&reopened,reopened.composition().layers.iter().find(|l|l.id==id).unwrap(),s.time()).unwrap(),"Cafe\u{301}");
        s.apply(vec![Command::Expression{layer:id.clone(),property:ta::PROPERTY.into(),value:Some(aetherflow_headless::expressions::Expression{version:2,enabled:true,source:"\"#\" + value".into()})}]);
        s.begin_live_text();
        assert!(s.authoring.live_layer.is_none());
        assert_eq!(s.authoring.source_expression_reveal.as_deref(),Some(id.as_str()));
        assert_eq!(ta::evaluated_at(&s.session.snapshot().document,&s.layer().unwrap(),s.time()).unwrap(),"#Cafe\u{301}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn inline_didot_keeps_native_art_and_paints_only_caret_feedback() {
        fn paints_glyphs(shape: &egui::Shape) -> bool {
            match shape {
                egui::Shape::Text(text) => text.opacity_factor > 0.,
                egui::Shape::Vec(shapes) => shapes.iter().any(paints_glyphs),
                _ => false,
            }
        }
        let font = "/System/Library/Fonts/Supplemental/Didot.ttc";
        assert!(std::path::Path::new(font).is_file());
        let mut s = studio();
        s.save_text(&TextDraft {
            content: "BLACK ORBIT".into(),
            font: font.into(),
            family: "Didot".into(),
            size: 96.,
            spacing: 5.,
            ..Default::default()
        })
        .unwrap();
        let initial = s.layer().unwrap();
        let initial_id = initial.id.clone();
        let doc = s.session.snapshot().document;
        let mut draft =
            aetherflow_headless::text::source(&doc, initial.source.as_ref().unwrap()).unwrap();
        let carets = aetherflow_headless::text::edit_carets(&draft, 1920, 1080).unwrap();
        assert_eq!(carets.len(), 12);
        assert!(carets.windows(2).all(|c| c[0].x < c[1].x));
        draft.spacing += 10.;
        let wider = aetherflow_headless::text::edit_carets(&draft, 1920, 1080).unwrap();
        assert!(wider.last().unwrap().x > carets.last().unwrap().x + 50.);
        s.begin_live_text();
        let ctx = egui::Context::default();
        let render_overlay = |s: &mut Studio, events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1920., 1080.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let doc = s.session.snapshot().document;
                    s.live_text_overlay(
                        ui,
                        &doc,
                        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1920., 1080.)),
                        1.,
                    );
                },
            );
            output.textures_delta.clear();
            output
        };
        let _ = render_overlay(&mut s, vec![]);
        let frame = render_overlay(&mut s, vec![]);
        assert!(frame
            .shapes
            .iter()
            .any(|s| matches!(s.shape, egui::Shape::LineSegment { .. })));
        assert!(!frame.shapes.iter().any(|s| paints_glyphs(&s.shape)));
        let _ = render_overlay(&mut s, vec![egui::Event::Text(" II".into())]);
        let layer = s.layer().unwrap();
        let doc = s.session.snapshot().document;
        let after =
            aetherflow_headless::text::source(&doc, layer.source.as_ref().unwrap()).unwrap();
        assert_eq!(layer.id, initial_id);
        assert_eq!(layer.position, initial.position);
        assert_eq!(layer.transform, initial.transform);
        assert_eq!(after.font, font);
        assert_eq!(after.spacing, 5.);
        assert_eq!(after.content, "BLACK ORBIT II");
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
    fn inline_event(s: &mut Studio, ctx: &egui::Context, events: Vec<egui::Event>) {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.,800.))),
                events,
                ..Default::default()
            },
            |ui| {
                s.app_shortcuts(ui.ctx());
                s.timeline_playback_shortcut(ui.ctx());
                let doc = s.session.snapshot().document;
                s.live_text_overlay(ui,&doc,
                    Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,700.)),1.);
            },
        );
        output.textures_delta.clear();
    }
    fn inline_pressed(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
        vec![egui::Event::Key{key,physical_key:None,pressed:true,repeat:false,modifiers}]
    }
    fn inline_selection(s: &Studio, ctx: &egui::Context) -> CCursorRange {
        let id=egui::Id::new(("live-type",s.authoring.live_session,s.authoring.live_layer.as_ref().unwrap()));
        egui::text_edit::TextEditState::load(ctx,id).unwrap().cursor.char_range().unwrap()
    }
    fn inline_source(s:&Studio)->TextDraft {
        let doc=s.session.snapshot().document;
        aetherflow_headless::text::source(&doc,&s.layer().unwrap().source.unwrap()).unwrap()
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn inline_native_shortcuts_adjust_real_pair_and_leading_without_timeline_leak() {
        use egui::Key::*;
        let mut s=studio();
        s.save_text(&TextDraft{content:"AVX\nABCD".into(),size:100.,..Default::default()}).unwrap();
        let layer=s.layer().unwrap();
        let ctx=egui::Context::default();
        s.begin_live_text();
        inline_event(&mut s,&ctx,vec![]);
        inline_event(&mut s,&ctx,vec![]);
        let command=egui::Modifiers::COMMAND;
        let shift=egui::Modifiers::SHIFT;
        let alt=egui::Modifiers::ALT;
        inline_event(&mut s,&ctx,inline_pressed(ArrowLeft,command));
        assert_eq!(inline_selection(&s,&ctx).primary.index.0,4);
        inline_event(&mut s,&ctx,inline_pressed(ArrowRight,shift));
        assert_eq!(inline_selection(&s,&ctx).as_sorted_char_range(),egui::text::CCursor::new(4).index..egui::text::CCursor::new(5).index);
        inline_event(&mut s,&ctx,inline_pressed(ArrowRight,command|shift));
        assert_eq!(inline_selection(&s,&ctx).primary.index.0,8);
        assert_eq!(inline_selection(&s,&ctx).secondary.index.0,4);
        // Native vertical selection follows visible lines, not the hidden font's wrapping.
        inline_event(&mut s,&ctx,inline_pressed(ArrowLeft,command));
        inline_event(&mut s,&ctx,inline_pressed(ArrowUp,shift));
        let selection=inline_selection(&s,&ctx);
        assert_eq!(selection.primary.index.0,0);
        assert_eq!(selection.secondary.index.0,4);
        inline_event(&mut s,&ctx,inline_pressed(ArrowUp,command));
        inline_event(&mut s,&ctx,inline_pressed(ArrowRight,egui::Modifiers::NONE));
        assert_eq!(inline_selection(&s,&ctx).primary.index.0,1);
        let original=inline_source(&s);
        let before_doc=s.session.snapshot().document;
        inline_event(&mut s,&ctx,inline_pressed(ArrowRight,alt));
        let kerned=inline_source(&s);
        assert_eq!(kerned.gap_adjustments.get(&1),Some(&0.01));
        assert_eq!(kerned.spacing,original.spacing);
        assert_ne!(aetherflow_headless::text::outlined_text(&kerned,960,540).unwrap(),aetherflow_headless::text::outlined_text(&original,960,540).unwrap());
        assert!(s.session.snapshot().document.required_features.iter().any(|f|f==aetherflow_headless::text::GAP_FEATURE));
        inline_event(&mut s,&ctx,inline_pressed(ArrowDown,alt));
        assert_eq!(inline_source(&s).leading,Some(original.line_step()+1.));
        assert_eq!(s.layer().unwrap().position,layer.position);
        assert_eq!(s.frame,0);
        assert!(!s.playing);
        inline_event(&mut s,&ctx,inline_pressed(Z,command));
        assert_eq!(inline_source(&s),kerned);
        inline_event(&mut s,&ctx,inline_pressed(Z,command));
        assert_eq!(s.session.snapshot().document,before_doc);
        inline_event(&mut s,&ctx,inline_pressed(Z,command|shift));
        assert_eq!(inline_source(&s),kerned);
        let doc=s.session.snapshot().document;
        let reopened=storage::parse_project(&storage::project_bytes(&doc,std::path::Path::new(&s.path)).unwrap()).unwrap();
        assert_eq!(aetherflow_headless::text::source(&reopened,s.layer().unwrap().source.as_ref().unwrap()).unwrap(),kerned);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn inline_review12_multiline_select_all_paints_every_row_and_survives_edits() {
        use egui::Key::*;
        let mut s=studio();
        let content="AVX\nABCD\nCafe\u{301}";
        s.save_text(&TextDraft{content:content.into(),size:100.,..Default::default()}).unwrap();
        let ctx=egui::Context::default();
        s.open_text_editor(true);
        inline_event(&mut s,&ctx,vec![]);
        inline_event(&mut s,&ctx,vec![]);
        inline_event(&mut s,&ctx,inline_pressed(A,egui::Modifiers::COMMAND));
        let range=inline_selection(&s,&ctx);
        assert_eq!(range.secondary.index.0,0);
        assert_eq!(range.primary.index.0,content.chars().count());
        let source=inline_source(&s);
        let doc=s.session.snapshot().document;
        let carets=aetherflow_headless::text::edit_carets(&source,doc.composition().width,doc.composition().height).unwrap();
        let rows=inline_selection_rows(&carets,0,content.chars().count());
        assert_eq!(rows.len(),3);
        assert_eq!(rows.iter().map(|(a,_,_)|a.line).collect::<Vec<_>>(),vec![0,1,2]);
        assert!(rows.iter().all(|(a,b,_)|a.x<b.x));
        assert_eq!(rows.iter().map(|(_,_,newline)|*newline).collect::<Vec<_>>(),vec![true,true,false]);
        inline_event(&mut s,&ctx,inline_pressed(ArrowRight,egui::Modifiers::ALT));
        assert_eq!(inline_source(&s).spacing,1.);
        inline_event(&mut s,&ctx,inline_pressed(ArrowUp,egui::Modifiers::COMMAND));
        inline_event(&mut s,&ctx,inline_pressed(ArrowRight,egui::Modifiers::NONE));
        inline_event(&mut s,&ctx,inline_pressed(ArrowRight,egui::Modifiers::ALT));
        assert_eq!(inline_source(&s).gap_adjustments.get(&1),Some(&0.01));
        let doc=s.session.snapshot().document;
        let entry=doc.assets.iter().find(|a|Some(&a.id)==s.layer().unwrap().source.as_ref()).unwrap();
        assert!(std::fs::read_to_string(entry.path.as_ref().unwrap()).unwrap().contains("<path"));
        assert_eq!(inline_source(&s).content,content);
        inline_event(&mut s,&ctx,inline_pressed(Z,egui::Modifiers::COMMAND));
        assert!(inline_source(&s).gap_adjustments.is_empty());
        assert_eq!(inline_source(&s).content,content);
        inline_event(&mut s,&ctx,inline_pressed(Escape,egui::Modifiers::NONE));
        assert!(s.authoring.live_layer.is_none());
        s.open_text_editor(true);
        inline_event(&mut s,&ctx,vec![]);
        inline_event(&mut s,&ctx,vec![]);
        assert!(s.authoring.live_layer.is_some());
        assert_eq!(inline_source(&s).content,content);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn inline_composition_pending_render_keeps_native_editor_and_full_selection() {
        use egui::Key::*;
        let mut s=studio();
        s.save_text(&TextDraft{content:"AVX\nABCD\nCafe\u{301}".into(),size:100.,..Default::default()}).unwrap();
        s.show_splash=false;
        let ctx=egui::Context::default();
        s.texture=Some(ctx.load_texture("last completed text render",egui::ColorImage::filled([4,4],Color32::WHITE),Default::default()));
        s.shown=Some((s.session.session_id(),s.session.revision(),s.frame));
        s.preview_composition=Some(s.session.document().composition().id.clone());
        let render=|s:&mut Studio,events| {
            let mut output=ctx.run_ui(egui::RawInput{
                screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1000.,700.))),
                events,..Default::default()
            },|ui|{
                let doc=s.session.snapshot().document;
                s.app_shortcuts(ui.ctx());
                s.composition_contents(ui,&ctx,&doc);
            });
            output.textures_delta.clear();
        };
        s.open_text_editor(true);
        render(&mut s,vec![]);
        render(&mut s,vec![]);
        render(&mut s,inline_pressed(A,egui::Modifiers::COMMAND));
        assert_eq!(inline_selection(&s,&ctx).as_sorted_char_range(),CCursor::new(0).index..CCursor::new(14).index);
        let old=s.shown;
        render(&mut s,inline_pressed(ArrowRight,egui::Modifiers::ALT));
        assert_eq!(inline_source(&s).spacing,1.);
        assert_eq!(s.shown,old);
        assert_ne!(s.shown.unwrap().1,s.session.revision());
        // Simulate real async preview still displaying the old revision:
        // two input events must work while it catches up.
        render(&mut s,inline_pressed(ArrowDown,egui::Modifiers::ALT));
        render(&mut s,inline_pressed(ArrowUp,egui::Modifiers::COMMAND));
        assert_eq!(inline_source(&s).leading,Some(121.));
        assert_eq!(inline_selection(&s,&ctx).primary.index.0,0);
        assert!(s.authoring.live_layer.is_some());
        assert_eq!(inline_source(&s).content,"AVX\nABCD\nCafe\u{301}");
        assert!(!s.playing);
    }

    #[cfg(target_os = "macos")]
    fn review12_text_close_reopen_fixture()->(Studio,Document,Document) {
        use egui::Key::*;
        let mut s=studio();
        let initial=s.session.document().composition().id.clone();
        s.new_composition();
        let text_comp=s.session.document().composition().id.clone();
        s.save_text(&TextDraft{content:"AVX\nABCD\nCafe\u{301}".into(),size:100.,..Default::default()}).unwrap();
        let layer=s.layer().unwrap().id;
        let ctx=egui::Context::default();
        s.open_text_editor(true);
        inline_event(&mut s,&ctx,vec![]);
        inline_event(&mut s,&ctx,vec![]);
        inline_event(&mut s,&ctx,inline_pressed(A,egui::Modifiers::COMMAND));
        inline_event(&mut s,&ctx,inline_pressed(ArrowUp,egui::Modifiers::COMMAND));
        inline_event(&mut s,&ctx,inline_pressed(ArrowRight,egui::Modifiers::NONE));
        inline_event(&mut s,&ctx,inline_pressed(ArrowRight,egui::Modifiers::ALT));
        let source=inline_source(&s);
        assert_eq!(source.gap_adjustments.get(&1),Some(&0.01));
        let before=s.session.snapshot().document;
        // Close the active tab without saving/deleting the composition.
        s.close_comp_tab(&text_comp);
        assert_eq!(s.session.document().composition().id,initial);
        assert!(s.authoring.live_layer.is_none());
        assert!(!s.ux.open_comps.contains(&text_comp));
        // Reopen through the actual Project/Timeline route while other views
        // are active, to verify no stale route hides the text.
        s.alpha.item_view=true;
        s.authoring.views.enabled=true;
        s.authoring.views.editor.enabled=true;
        s.ux.viewer_focus="Node Editor".into();
        s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::NodeEditor;
        s.open_authored_comp(&text_comp);
        assert_eq!(s.session.document().composition().id,text_comp);
        assert!(s.ux.open_comps.contains(&text_comp));
        assert!(!s.alpha.item_view);
        assert!(!s.smart_viewer_is_node());
        assert!(s.editor_view().is_none());
        assert!(s.shown.is_none()&&s.native_preview_key.is_none());
        assert!(s.preview_composition.is_none());
        s.select_layer(&layer);
        assert_eq!(inline_source(&s),source);
        assert!(s.layer().unwrap().visible);
        assert_eq!(s.session.document().composition(),before.composition());
        let after=s.session.snapshot().document;
        s.open_text_editor(true);
        inline_event(&mut s,&ctx,vec![]);
        inline_event(&mut s,&ctx,vec![]);
        inline_event(&mut s,&ctx,inline_pressed(A,egui::Modifiers::COMMAND));
        assert_eq!(inline_selection(&s,&ctx).as_sorted_char_range(),CCursor::new(0).index..CCursor::new(14).index);
        inline_event(&mut s,&ctx,inline_pressed(Enter,egui::Modifiers::CTRL));
        assert!(s.authoring.live_layer.is_none());
        assert_eq!(inline_source(&s),source);
        // Existing live edits persist through Control+Enter, while normal
        // Return continues to insert a newline in text edit.
        s.open_text_editor(true);
        inline_event(&mut s,&ctx,vec![]);
        inline_event(&mut s,&ctx,vec![]);
        inline_event(&mut s,&ctx,inline_pressed(Enter,egui::Modifiers::NONE));
        assert!(s.authoring.live_layer.is_some());
        assert_eq!(inline_source(&s).content,format!("{}\n",source.content));
        inline_event(&mut s,&ctx,inline_pressed(Z,egui::Modifiers::COMMAND));
        inline_event(&mut s,&ctx,inline_pressed(Escape,egui::Modifiers::NONE));
        assert_eq!(inline_source(&s),source);
        (s,before,after)
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn inline_review12_close_reopen_restores_text_visibility_and_edit_route() {
        let _=review12_text_close_reopen_fixture();
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires native GPU"]
    fn native_inline_review12_close_reopen_renders_identical_glyph_pixels() {
        let (s,before,after)=review12_text_close_reopen_fixture();
        let draw=|doc:&Document| {
            // The test's authored text comp has no background layer: alpha
            // is real outlined glyph coverage, not an opaque backing card.
            let frame=render::at_time_gpu_cancelable(doc,Time::new(0,1).unwrap(),&||false).unwrap();
            let image=frame.readback_image().unwrap();
            assert!(image.pixels.iter().filter(|p|p[3]>0.&&p[0]>0.5).count()>100);
            image
        };
        let a=draw(&before);
        let b=draw(&after);
        assert_eq!(a.pixels,b.pixels);
        let path=std::path::Path::new(&s.path);
        storage::atomic_write(path,&storage::project_bytes(&after,path).unwrap(),storage::Fault::None).unwrap();
        let reopened=storage::open(path).unwrap();
        assert_eq!(draw(&reopened).pixels,a.pixels);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn inline_review12_repeated_pair_kerning_ui_benchmark() {
        use egui::Key::*;
        let mut s=studio();
        s.save_text(&TextDraft{content:"AVX\nABCD\nCafe\u{301}".into(),size:100.,..Default::default()}).unwrap();
        let ctx=egui::Context::default();
        s.open_text_editor(true);
        inline_event(&mut s,&ctx,vec![]);
        inline_event(&mut s,&ctx,vec![]);
        s.profiler.start();
        inline_event(&mut s,&ctx,inline_pressed(ArrowUp,egui::Modifiers::COMMAND));
        inline_event(&mut s,&ctx,inline_pressed(ArrowRight,egui::Modifiers::NONE));
        for n in 0..12{
            // Match artist's repeated individual pair nudges. Keep the
            // amount bounded to avoid glyph crossing or unsupported joins.
            let key=if n%2==0{ArrowRight}else{ArrowLeft};
            inline_event(&mut s,&ctx,inline_pressed(key,egui::Modifiers::ALT));
            assert_eq!(inline_source(&s).gap_adjustments.get(&1).copied().unwrap_or(0.),if n%2==0{0.01}else{0.});
            assert_eq!(inline_selection(&s,&ctx).primary.index.0,1);
        }
        let samples=s.profiler.text_ui_snapshot();
        let moves=samples.iter().filter(|r|!r.changed).collect::<Vec<_>>();
        let edits=samples.iter().filter(|r|r.changed).collect::<Vec<_>>();
        assert_eq!(moves.len(),2);
        assert_eq!(edits.len(),12);
        assert!(moves.iter().all(|r|r.revision_before==r.revision_after&&r.build.outline_ms==0.&&r.build.managed_svg_ms==0.));
        assert!(edits.iter().all(|r|r.revision_after!=r.revision_before&&r.presentation_wall_ms.is_none()));
        println!("TEXT_PAIR_KERNING_UI {}",serde_json::to_string(&samples).unwrap());
        // No worker runs in this main-thread benchmark. Actual presentation
        // must be measured by the separately running native preview worker.
    }

    // Reproduce Review18 comp 18: select several original logical letters
    // in the composition, then click the actual Font panel switch OFF.
    #[cfg(target_os="macos")]
    fn selected_inline_synthesis_proof(mut s:Studio,mut check:impl FnMut(&Document,&str)) {
        use egui::Key::*;
        let original=inline_source(&s);
        assert!(original.synthesis.all_caps&&original.synthesis.faux_bold&&original.synthesis.faux_italic);
        let content=original.content.clone();
        let ctx=egui::Context::default();
        s.begin_live_text();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut output=ctx.run_ui(egui::RawInput {
                screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1200.,800.))),
                events,..Default::default()
            },|ui|{
                s.app_shortcuts(ui.ctx());
                let doc=s.session.snapshot().document;
                // Deliberately evaluate the composition before Font, so the
                // pointer-down event must use the previous Font panel region.
                s.live_text_overlay(ui,&doc,Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(800.,700.)),1.);
                egui::Area::new(egui::Id::new("synthesis-regression-font-panel"))
                    .fixed_pos(egui::pos2(850.,10.)).show(ui.ctx(),|ui|{
                        ui.set_width(320.);
                        s.font_panel(ui);
                    });
            });
            output.textures_delta.clear();
        };
        draw(&mut s,vec![]);
        draw(&mut s,vec![]);
        draw(&mut s,inline_pressed(ArrowUp,egui::Modifiers::COMMAND));
        for _ in 0..3 {
            draw(&mut s,inline_pressed(ArrowRight,egui::Modifiers::SHIFT));
        }
        let range=inline_selection(&s,&ctx);
        assert_eq!(range.as_sorted_char_range(),egui::text::CCursor::new(0).index..egui::text::CCursor::new(3).index);
        let click=|s:&mut Studio,index:usize|{
            let (_,buttons)=ctx.data(|d|d.get_temp::<(u64,Vec<Rect>)>(egui::Id::new("inline-synthesis-buttons"))).unwrap();
            let pos=buttons[index].center();
            for pressed in [true,false] {
                draw(s,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);
                assert!(s.authoring.live_layer.is_some(),"Font click ended inline edit");
            }
            draw(s,vec![]);
            assert_eq!(inline_selection(s,&ctx).as_sorted_char_range(),range.as_sorted_char_range());
            assert_eq!(inline_source(s).content,content);
            assert_eq!(s.authoring.text.as_ref().unwrap(),&inline_source(s));
        };
        check(s.session.document(),"both-on");
        click(&mut s,1);
        let bold_off=inline_source(&s);
        assert!(!bold_off.synthesis.faux_bold&&bold_off.synthesis.faux_italic);
        check(s.session.document(),"bold-off");
        draw(&mut s,inline_pressed(Z,egui::Modifiers::COMMAND));
        assert_eq!(inline_source(&s),original);
        check(s.session.document(),"bold-undo");
        draw(&mut s,inline_pressed(Z,egui::Modifiers::COMMAND|egui::Modifiers::SHIFT));
        assert_eq!(inline_source(&s),bold_off);
        click(&mut s,1);
        click(&mut s,2);
        let italic_off=inline_source(&s);
        assert!(italic_off.synthesis.faux_bold&&!italic_off.synthesis.faux_italic);
        check(s.session.document(),"italic-off");
        click(&mut s,1);
        let both_off=inline_source(&s);
        assert!(!both_off.synthesis.faux_bold&&!both_off.synthesis.faux_italic);
        check(s.session.document(),"both-off");
        draw(&mut s,inline_pressed(Escape,egui::Modifiers::NONE));
        assert!(s.authoring.live_layer.is_none());
        let path=std::path::Path::new(&s.path);
        storage::atomic_write(path,&storage::project_bytes(s.session.document(),path).unwrap(),storage::Fault::None).unwrap();
        let reopened=storage::open(path).unwrap();
        check(&reopened,"reopened");
        let source=s.layer().unwrap().source.unwrap();
        assert_eq!(aetherflow_headless::text::source(&reopened,&source).unwrap(),both_off);
    }
    #[cfg(target_os="macos")]
    fn review18_style_interaction_fixture()->Studio{
        let mut s=studio();
        if let Some(path)=std::env::var_os("AF_REVIEW18_FROZEN_TEXT_FIXTURE") {
            // Read-only frozen fixture; all generated SVGs and project
            // writes go into studio()'s unique temporary directory.
            let mut doc=storage::open(std::path::Path::new(&path)).unwrap();
            doc.active_composition=Some("review13-text-style".into());
            s.session=Session::new(doc).unwrap();
            s.select_layer("review13-text-style-review12-text-edit");
            s.sync_fields();
        } else {
            s.new_composition();
            s.save_text(&TextDraft{content:"Straße\nAVATAR".into(),font:"/System/Library/Fonts/Supplemental/Arial.ttf".into(),size:82.,synthesis:aetherflow_headless::text::TextSynthesis{all_caps:true,faux_bold:true,faux_italic:true},..Default::default()}).unwrap();
        }
        s
    }
    #[cfg(target_os="macos")]
    #[test]
    fn font_switch_off_preserves_inline_text_selection_and_undo(){
        selected_inline_synthesis_proof(review18_style_interaction_fixture(),|doc,_|{
            let layer=doc.composition().layers.iter().rev().find(|l|l.source.as_ref().and_then(|id|aetherflow_headless::text::source(doc,id)).is_some()).unwrap();
            let asset=doc.assets.iter().find(|a|Some(&a.id)==layer.source.as_ref()).unwrap();
            let svg=std::fs::read_to_string(asset.path.as_ref().unwrap()).unwrap();
            assert!(svg.contains("<path"),"No glyph outlines after changing synthesis");
        });
    }
    #[cfg(target_os="macos")]
    #[test]
    #[ignore="requires native GPU"]
    fn font_switch_off_preserves_visible_glyph_pixels_on_reopen(){
        let mut images=std::collections::BTreeMap::new();
        selected_inline_synthesis_proof(review18_style_interaction_fixture(),|doc,label|{
            let img=render::at_time_gpu_cancelable(doc,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
            // Actual comp18 has opaque navy background: alpha is insufficient.
            let white=img.pixels.iter().filter(|p|p[3]>0.5&&p[0]>0.65&&p[1]>0.65&&p[2]>0.65).count();
            assert!(white>100,"{label}: visible glyphs disappeared ({white} white pixels)");
            images.insert(label.to_owned(),img.pixels);
        });
        assert_ne!(images["both-on"],images["bold-off"]);
        assert_ne!(images["both-on"],images["italic-off"]);
        assert_eq!(images["both-on"],images["bold-undo"]);
        assert_eq!(images["both-off"],images["reopened"]);
    }

    #[cfg(target_os="macos")]
    #[test]
    #[ignore="requires native GPU"]
    fn native_text_style_toggles_preserve_original_content_and_render_on_reopen(){
        let mut s=studio();
        s.new_composition();
        let content="Straße\nAvx";
        s.save_text(&TextDraft{content:content.into(),size:80.,..Default::default()}).unwrap();
        let draw=|doc:&Document|{
            let image=render::at_time_gpu_cancelable(doc,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
            assert!(image.pixels.iter().filter(|p|p[3]>0.).count()>100);
            image
        };
        let before=draw(s.session.document());
        let original=inline_source(&s);
        let mut style=original.clone();
        style.synthesis.all_caps=true;
        s.apply_text_selection(&original,&style).unwrap();
        let caps=draw(s.session.document());
        assert_ne!(caps.pixels,before.pixels);
        let prev=inline_source(&s);
        style.synthesis.faux_bold=true;
        s.apply_text_selection(&prev,&style).unwrap();
        let bold=draw(s.session.document());
        assert_ne!(bold.pixels,caps.pixels);
        let prev=inline_source(&s);
        style.synthesis.faux_italic=true;
        s.apply_text_selection(&prev,&style).unwrap();
        let italic=draw(s.session.document());
        assert_ne!(italic.pixels,bold.pixels);
        assert_eq!(inline_source(&s).content,content);
        let path=std::path::Path::new(&s.path);
        storage::atomic_write(path,&storage::project_bytes(s.session.document(),path).unwrap(),storage::Fault::None).unwrap();
        let reopened=storage::open(path).unwrap();
        assert_eq!(draw(&reopened).pixels,italic.pixels);
        s.history(false);
        assert_eq!(draw(s.session.document()).pixels,bold.pixels);
        s.history(true);
        assert_eq!(draw(s.session.document()).pixels,italic.pixels);
        let prev=inline_source(&s);
        s.apply_text_selection(&prev,&original).unwrap();
        assert_eq!(draw(s.session.document()).pixels,before.pixels);
        assert_eq!(inline_source(&s).content,content);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn inline_pair_kerning_apples_to_apples_wall_benchmark() {
        use egui::Key::*;
        let mut s=studio();
        s.save_text(&TextDraft{content:"AVX\nABCD\nCafe\u{301}".into(),size:100.,..Default::default()}).unwrap();
        let ctx=egui::Context::default();
        s.begin_live_text();
        inline_event(&mut s,&ctx,vec![]);
        inline_event(&mut s,&ctx,vec![]);
        inline_event(&mut s,&ctx,inline_pressed(ArrowUp,egui::Modifiers::COMMAND));
        inline_event(&mut s,&ctx,inline_pressed(ArrowRight,egui::Modifiers::NONE));
        let mut timings=Vec::new();
        for n in 0..12 {
            let key=if n%2==0{ArrowRight}else{ArrowLeft};
            let start=Instant::now();
            inline_event(&mut s,&ctx,inline_pressed(key,egui::Modifiers::ALT));
            timings.push(start.elapsed().as_secs_f64()*1000.);
            assert_eq!(inline_source(&s).gap_adjustments.get(&1).copied().unwrap_or(0.),if n%2==0{0.01}else{0.});
            assert_eq!(inline_selection(&s,&ctx).primary.index.0,1);
        }
        let mut sorted=timings.clone();
        sorted.sort_by(f64::total_cmp);
        println!("TEXT_PAIR_WALL_MS {}",serde_json::json!({"samples":timings,"median":(sorted[5]+sorted[6])/2.}));
        // No GPU, actual native UI processing including layout, font work,
        // managed SVG writing, document validation and one project commit.
    }

    #[cfg(target_os="macos")]
    fn font_layout_fixture()->Studio {
        let mut s=studio();
        s.new_composition();
        s.save_text(&TextDraft{content:"Typography".into(),size:96.,..Default::default()}).unwrap();
        s.authoring.fonts_loaded=true;
        s.authoring.fonts=vec![FontChoice{label:"ArialMT".into(),family:"Arial".into(),path:"/System/Library/Fonts/Supplemental/Arial.ttf".into(),weight:400,style:"normal".into()}];
        s
    }

    #[cfg(target_os="macos")]
    #[test]
    fn font_character_paragraph_cards_fit_and_apply_alignment_to_current_selection(){
        let mut s=font_layout_fixture();
        let first=s.layer().unwrap().id;
        s.save_text(&TextDraft{content:"Second".into(),..Default::default()}).unwrap();
        let second=s.layer().unwrap().id;
        s.save_text(&TextDraft{content:"Unselected".into(),..Default::default()}).unwrap();
        let third=s.layer().unwrap().id;
        s.select_layer(&second);
        s.ux.selected.insert(first.clone());
        let ctx=egui::Context::default();
        let draw=|s:&mut Studio,width:f32,events:Vec<egui::Event>|{
            let mut output=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(width,650.))),events,..Default::default()},|ui|s.font_panel(ui));
            output.textures_delta.clear();
            output
        };
        for width in [190.,360.]{
            draw(&mut s,width,vec![]);
            let output=draw(&mut s,width,vec![]);
            let (character,paragraph)=ctx.data(|d|d.get_temp::<(Rect,Rect)>(egui::Id::new("font-section-rects"))).unwrap();
            assert!(character.right()<=width&&paragraph.right()<=width&&character.left()>=0.);
            assert!(paragraph.top()>character.bottom());
            let labels=output.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(text)=>Some(text.galley.text()),_=>None}).collect::<Vec<_>>();
            assert!(labels.contains(&"CHARACTER")&&labels.contains(&"PARAGRAPH"));
            assert!(!labels.iter().any(|label|["Edit in Composition","Source Text","Set Source Text Key","Source Text Expression","Install fonts…","Refresh"].contains(label)));
        }
        let _=draw(&mut s,190.,vec![]);
        let _=draw(&mut s,190.,vec![]);
        let rects=ctx.data(|d|d.get_temp::<[Rect;3]>(egui::Id::new("font-alignment-rects"))).unwrap();
        let pos=rects[1].center();
        for pressed in [true,false]{
            draw(&mut s,190.,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}]);
        }
        let read=|s:&Studio,id:&str|{
            let doc=s.session.document();
            let layer=doc.composition().layers.iter().find(|l|l.id==id).unwrap();
            aetherflow_headless::text::source(doc,layer.source.as_ref().unwrap()).unwrap()
        };
        assert_eq!(read(&s,&first).alignment,"middle");
        assert_eq!(read(&s,&second).alignment,"middle");
        assert_eq!(read(&s,&third).alignment,"start");
        assert_eq!(read(&s,&first).content,"Typography");
        assert_eq!(read(&s,&second).content,"Second");
        s.history(false);
        assert_eq!(read(&s,&first).alignment,"start");
        assert_eq!(read(&s,&second).alignment,"start");
        s.deselect_layers();
        let output=draw(&mut s,190.,vec![]);
        assert!(output.shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Text(text) if text.galley.text()=="Select a text layer.")));
    }

    #[cfg(target_os="macos")]
    #[test]
    #[ignore="requires native Metal offscreen widget capture"]
    fn capture_font_character_paragraph_widgets(){
        let directory=std::path::PathBuf::from(std::env::var_os("AFS_FONT_LAYOUT_PROOF_DIR").expect("explicit output directory"));
        assert!(directory.is_absolute());
        std::fs::create_dir_all(&directory).unwrap();
        let mut s=font_layout_fixture();
        for width in [190,360]{
            let ctx=property_ui_capture::capture_context();
            let mut output=ctx.run_ui(property_ui_capture::capture_raw_input(width,650,2.),|ui|s.font_panel(ui));
            output.append(ctx.run_ui(property_ui_capture::capture_raw_input(width,650,2.),|ui|s.font_panel(ui)));
            property_ui_capture::render_full_output_to_png(&ctx,output,width,650,&directory.join(format!("Font-Character-Paragraph-{width}-offscreen.png")));
        }
    }

    #[cfg(target_os="macos")]
    #[test]
    fn native_character_baseline_pointer_select_colon_and_preserve_countdown_keys(){
        let mut s=studio();
        s.save_text(&TextDraft{content:"05:00".into(),font:"/System/Library/Fonts/Supplemental/DIN Alternate Bold.ttf".into(),size:178.,weight:700,spacing:20.,..Default::default()}).unwrap();
        let id=s.layer().unwrap().id;
        let track=aetherflow_headless::document::Track{property:aetherflow_headless::text_animation::PROPERTY.into(),interpolation:"hold".into(),keys:(0..4).map(|n|aetherflow_headless::document::Key{time:Time::new(n,1).unwrap(),value:serde_json::json!(format!("{:02}:{:02}",(300-n)/60,(300-n)%60)),tangents:None}).collect()};
        s.apply(vec![Command::Track{layer:id.clone(),value:track.clone()}]);
        let before=s.session.document().clone();let ctx=egui::Context::default();
        let draw=|s:&mut Studio,events:Vec<egui::Event>|{
            let mut output=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(360.,900.))),events,..Default::default()},|ui|s.font_panel(ui));output.textures_delta.clear();
        };
        let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        draw(&mut s,vec![]);draw(&mut s,vec![]);
        let pos=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("text-baseline-combo"))).unwrap().center();
        for pressed in [true,false]{draw(&mut s,vec![egui::Event::PointerMoved(pos),button(pos,pressed)]);}
        draw(&mut s,vec![]);
        let colon=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new(("text-baseline-option",2usize)))).unwrap().center();
        for pressed in [true,false]{draw(&mut s,vec![egui::Event::PointerMoved(colon),button(colon,pressed)]);}
        draw(&mut s,vec![]);
        let number=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("text-baseline-value"))).unwrap().center();
        draw(&mut s,vec![egui::Event::PointerMoved(number),button(number,true)]);
        let end=number+egui::vec2(24.,0.);
        draw(&mut s,vec![egui::Event::PointerMoved(end)]);
        draw(&mut s,vec![button(end,false)]);
        let d=s.session.document();let l=d.composition().layers.iter().find(|l|l.id==id).unwrap();let src=aetherflow_headless::text::source(d,l.source.as_ref().unwrap()).unwrap();
        assert_eq!(src.content,"05:00");assert_eq!(src.baseline_offsets.len(),1);assert!(src.baseline_offsets.get(&2).is_some_and(|x|*x>0.));
        assert_eq!(l.tracks.iter().find(|t|t.property==aetherflow_headless::text_animation::PROPERTY).unwrap(),&track);
        assert_eq!(l.name,before.composition().layers.iter().find(|l|l.id==id).unwrap().name);
        draw(&mut s,vec![]);let reset=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("text-baseline-reset"))).unwrap().center();
        for pressed in [true,false]{draw(&mut s,vec![egui::Event::PointerMoved(reset),button(reset,pressed)]);}
        let d=s.session.document();let l=d.composition().layers.iter().find(|l|l.id==id).unwrap();assert!(aetherflow_headless::text::source(d,l.source.as_ref().unwrap()).unwrap().baseline_offsets.is_empty());assert_eq!(l.tracks.iter().find(|t|t.property==aetherflow_headless::text_animation::PROPERTY).unwrap(),&track);
    }
    #[test]
    fn font_synthesis_icon_toggles_fit_narrow_wide_and_accept_pointer_keyboard(){
        let ctx=egui::Context::default();
        let mut style=aetherflow_headless::text::TextSynthesis::default();
        let draw=|style:&mut aetherflow_headless::text::TextSynthesis,width:f32,events:Vec<egui::Event>|{
            let mut responses=None;
            let mut output=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(width,220.))),events,..Default::default()},|ui|{
                responses=Some(font_synthesis_buttons(ui,style));
            });
            output.textures_delta.clear();
            responses.unwrap()
        };
        let _=draw(&mut style,300.,vec![]);
        let wide=draw(&mut style,300.,vec![]);
        assert!(wide.windows(2).all(|r|(r[0].rect.top()-r[1].rect.top()).abs()<1.));
        let _=draw(&mut style,94.,vec![]);
        let narrow=draw(&mut style,94.,vec![]);
        assert!(narrow.iter().all(|r|r.rect.left()>=0.&&r.rect.right()<=94.));
        let click=|style:&mut aetherflow_headless::text::TextSynthesis,pos:egui::Pos2|{
            draw(style,94.,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed:true,modifiers:egui::Modifiers::NONE}]);
            draw(style,94.,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed:false,modifiers:egui::Modifiers::NONE}]);
        };
        click(&mut style,narrow[0].rect.center());
        assert!(style.all_caps);
        let now=draw(&mut style,94.,vec![]);
        click(&mut style,now[1].rect.center());
        assert!(style.faux_bold);
        let now=draw(&mut style,94.,vec![]);
        ctx.memory_mut(|memory|memory.request_focus(now[2].id));
        draw(&mut style,94.,inline_pressed(egui::Key::Space,egui::Modifiers::NONE));
        assert!(style.faux_italic);
        assert!(style.all_caps&&style.faux_bold);
    }

    #[cfg(target_os="macos")]
    fn review13_text_typography_fixture()->(Studio,Document,Document){
        use egui::Key::*;
        let mut s=studio();
        s.new_composition();
        s.save_text(&TextDraft{content:"AVX\nABCD\nCafe\u{301}".into(),size:100.,..Default::default()}).unwrap();
        let before=s.session.snapshot().document;
        let original_layer=s.layer().unwrap();
        let ctx=egui::Context::default();
        s.begin_live_text();
        inline_event(&mut s,&ctx,vec![]);
        inline_event(&mut s,&ctx,vec![]);
        let command=egui::Modifiers::COMMAND;
        let alt=egui::Modifiers::ALT;
        let shift=egui::Modifiers::SHIFT;
        inline_event(&mut s,&ctx,inline_pressed(A,command));
        let id=egui::Id::new(("live-type",s.authoring.live_session,s.authoring.live_layer.as_ref().unwrap()));
        // A real widget focus transfer without an artist click or exit:
        // the next typed character must still replace the selected text.
        ctx.memory_mut(|memory|memory.surrender_focus(id));
        inline_event(&mut s,&ctx,vec![egui::Event::Text("AVX\nABCD\nCafe\u{301}".into())]);
        assert!(s.authoring.live_layer.is_some());
        assert_eq!(inline_source(&s).content,"AVX\nABCD\nCafe\u{301}");
        inline_event(&mut s,&ctx,inline_pressed(A,command));
        ctx.memory_mut(|memory|memory.request_focus(egui::Id::new("transient-focus-owner")));
        inline_event(&mut s,&ctx,vec![egui::Event::Text("AVX\nABCD\nCafe\u{301}! ".into())]);
        assert!(s.authoring.live_layer.is_some());
        assert_eq!(inline_source(&s).content,"AVX\nABCD\nCafe\u{301}! ");
        inline_event(&mut s,&ctx,inline_pressed(ArrowUp,command));
        inline_event(&mut s,&ctx,inline_pressed(ArrowRight,egui::Modifiers::NONE));
        let adjust=|s:&mut Studio,key,mods|inline_event(s,&ctx,inline_pressed(key,mods));
        adjust(&mut s,ArrowRight,alt);
        assert!((inline_source(&s).gap_adjustments[&1]-0.01).abs()<1e-9);
        adjust(&mut s,ArrowRight,alt|shift);
        assert!((inline_source(&s).gap_adjustments[&1]-0.11).abs()<1e-9);
        assert_eq!(inline_selection(&s,&ctx).primary.index.0,1);
        adjust(&mut s,ArrowLeft,alt|shift);
        assert!((inline_source(&s).gap_adjustments[&1]-0.01).abs()<1e-9);
        adjust(&mut s,ArrowDown,alt);
        assert_eq!(inline_source(&s).leading,Some(121.));
        adjust(&mut s,ArrowDown,alt|shift);
        assert_eq!(inline_source(&s).leading,Some(131.));
        adjust(&mut s,ArrowUp,alt|shift);
        assert_eq!(inline_source(&s).leading,Some(121.));
        let punctuation=|s:&mut Studio,key,mods,symbol:&str|{
            let mut events=inline_pressed(key,mods);
            if let egui::Event::Key{physical_key,..}=&mut events[0]{*physical_key=Some(key);}
            events.push(egui::Event::Text(symbol.into()));
            inline_event(s,&ctx,events);
        };
        punctuation(&mut s,Period,alt,"≥");
        assert_eq!(inline_source(&s).size,101.);
        punctuation(&mut s,Period,alt|shift,"˘");
        assert_eq!(inline_source(&s).size,111.);
        punctuation(&mut s,Comma,alt,"≤");
        assert_eq!(inline_source(&s).size,110.);
        punctuation(&mut s,Comma,alt|shift,"¯");
        assert_eq!(inline_source(&s).size,100.);
        assert_eq!(inline_source(&s).content,"AVX\nABCD\nCafe\u{301}! ");
        // Held arrow key repeat events share one source update per input frame.
        let keys=(0..3).map(|_|egui::Event::Key{key:ArrowRight,physical_key:Some(ArrowRight),pressed:true,repeat:true,modifiers:alt}).collect::<Vec<_>>();
        inline_event(&mut s,&ctx,keys);
        assert!((inline_source(&s).gap_adjustments[&1]-0.04).abs()<1e-9);
        adjust(&mut s,Z,command);
        assert!((inline_source(&s).gap_adjustments[&1]-0.01).abs()<1e-9);
        adjust(&mut s,Z,command|shift);
        assert!((inline_source(&s).gap_adjustments[&1]-0.04).abs()<1e-9);
        adjust(&mut s,ArrowRight,shift);
        assert_eq!(inline_selection(&s,&ctx).as_sorted_char_range(),CCursor::new(1).index..CCursor::new(2).index);
        assert_eq!(s.layer().unwrap().position,original_layer.position);
        assert_eq!(s.layer().unwrap().transform,original_layer.transform);
        assert_eq!(s.frame,0);
        assert!(!s.playing);
        adjust(&mut s,Enter,egui::Modifiers::CTRL);
        assert!(s.authoring.live_layer.is_none());
        let after=s.session.snapshot().document;
        (s,before,after)
    }
    #[cfg(target_os="macos")]
    #[test]
    fn inline_review13_typing_focus_and_one_ten_pixel_typography_steps(){
        let (s,_,after)=review13_text_typography_fixture();
        let path=std::path::Path::new(&s.path);
        storage::atomic_write(path,&storage::project_bytes(&after,path).unwrap(),storage::Fault::None).unwrap();
        let reopened=storage::open(path).unwrap();
        let source=s.layer().unwrap().source.unwrap();
        assert_eq!(aetherflow_headless::text::source(&reopened,&source).unwrap().content,"AVX\nABCD\nCafe\u{301}! ");
        assert_eq!(aetherflow_headless::text::source(&reopened,&source),aetherflow_headless::text::source(&after,&source));
    }
    #[cfg(target_os="macos")]
    #[test]
    fn inline_review13_caret_exceeds_ink_height_at_zoom_preserves_faux_slant(){
        let mut text=TextDraft{content:"x\nAV\nCafe\u{301}".into(),size:100.,..Default::default()};
        text.synthesis.faux_italic=true;
        let carets=aetherflow_headless::text::edit_carets(&text,640,480).unwrap();
        for caret in carets.iter().filter(|c|c.cluster_start){
            for zoom in [0.25,1.,2.,4.]{
                let (a,b)=inline_caret_endpoints(caret,text.size as f32,zoom);
                assert!(a[1]<caret.top&&b[1]>caret.bottom);
                assert!(b[1]-a[1]>=95.);
                let actual=(caret.bottom_dx-caret.top_dx)/(caret.bottom-caret.top);
                assert!(((b[0]-a[0])/(b[1]-a[1])-actual).abs()<1e-5);
            }
        }
    }
    #[cfg(target_os="macos")]
    #[test]
    #[ignore="requires native GPU"]
    fn native_inline_review13_typography_steps_render_and_save_reopen(){
        let (s,before,after)=review13_text_typography_fixture();
        let draw=|doc:&Document|{
            let image=render::at_time_gpu_cancelable(doc,Time::new(0,1).unwrap(),&||false).unwrap().readback_image().unwrap();
            assert!(image.pixels.iter().filter(|p|p[3]>0.).count()>100);
            image
        };
        let a=draw(&before);let b=draw(&after);
        assert_ne!(a.pixels,b.pixels);
        let path=std::path::Path::new(&s.path);
        storage::atomic_write(path,&storage::project_bytes(&after,path).unwrap(),storage::Fault::None).unwrap();
        assert_eq!(draw(&storage::open(path).unwrap()).pixels,b.pixels);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn inline_unicode_horizontal_selection_and_deletion_preserve_clusters() {
        use egui::Key::*;
        let mut s=studio();
        s.save_text(&TextDraft{content:"A\u{301}B".into(),size:60.,..Default::default()}).unwrap();
        let ctx=egui::Context::default();
        s.begin_live_text();
        inline_event(&mut s,&ctx,vec![]);
        inline_event(&mut s,&ctx,vec![]);
        inline_event(&mut s,&ctx,inline_pressed(Home,egui::Modifiers::NONE));
        inline_event(&mut s,&ctx,inline_pressed(ArrowRight,egui::Modifiers::SHIFT));
        let range=inline_selection(&s,&ctx);
        assert_eq!(range.secondary.index.0,0);
        assert_eq!(range.primary.index.0,2);
        inline_event(&mut s,&ctx,inline_pressed(Backspace,egui::Modifiers::NONE));
        assert_eq!(inline_source(&s).content,"B");
        inline_event(&mut s,&ctx,vec![egui::Event::Paste("é".into())]);
        assert_eq!(inline_source(&s).content,"éB");
        assert!(!s.playing);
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
