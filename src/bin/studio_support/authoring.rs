use super::*;
use aetherflow_headless::document::{ProjectItem, Track};
use std::collections::{BTreeMap, BTreeSet};

pub use aetherflow_headless::text::TextSource as TextDraft;
#[derive(Clone)]
pub struct EffectModuleSnapshot {
    pub history_index: usize,
    pub effects: Vec<aetherflow_headless::document::Effect>,
    pub closed: BTreeSet<usize>,
    pub selected: BTreeSet<usize>,
}
#[derive(Clone)]
pub(super) struct PrecomposeDraft {
    session: u64,
    revision: u64,
    parent: String,
    selected: BTreeSet<String>,
    name: String,
    open_result: bool,
    focus: bool,
    error: String,
}
#[derive(Clone,Debug,PartialEq)]
pub struct ShapeKeySelection {
    pub session:u64,
    pub composition:String,
    pub layer:String,
    pub modifier:String,
    pub property:String,
    pub time:aetherflow_headless::document::Time,
}

#[derive(Default)]
pub struct State {
    pub(super) spatial_path: super::spatial_path_ui::State,
    pub(super) precompose: Option<PrecomposeDraft>,
    pub guides: rulers::State,
    pub views: four_views::State,
    pub comp_gizmo: comp_gizmo::State,
    pub effect_origin: Option<(u64,String,Option<String>)>,
    pub effect_clipboard: Option<Vec<aetherflow_headless::document::Effect>>,
    pub effect_anchor: Option<usize>,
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
    pub shape_key: Option<ShapeKeySelection>,
    pub reveal_shape_key: bool,
    pub effect_key_revision: Option<(u64, u64)>,
    pub key_context: Option<(u64, String)>,
    pub graph_scrub: bool,
    pub tangent_drag: Option<graph_tangents::Drag>,
    pub graph_handles: BTreeSet<graph_tangents::HandleId>,
    pub graph_handle_context: Option<(u64,String,String,key_selection::TrackTarget)>,
    pub graph_handle_revision:Option<u64>,
    pub graph_handle_visible:BTreeSet<String>,
    pub graph_marquee: Option<graph_tangents::GraphMarquee>,
    pub work_drag: Option<(i64, i64, u8)>,
    pub scale_drag: Option<(Layer, [f64; 2], egui::Pos2)>,
    pub graph: bool,
    pub graph_plot: Option<Rect>,
    #[cfg(test)]
    pub graph_fit_button: Option<Rect>,
    pub graph_property: String,
    pub graph_target: key_selection::TrackTarget,
    pub graph_axis: usize,
    pub graph_compare: bool,
    pub graph_channel_context: Option<(u64,String,String)>,
    pub graph_channels: BTreeSet<String>,
    pub graph_multi_drag: Option<graph_multi::KeyDrag>,
    pub graph_overshoot: bool,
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
    pub live_text_frame: i64,
    pub source_expression_reveal: Option<String>,
    pub live_history_revision: u64,
    pub live_history_edits: usize,
    pub live_history_redos: usize,
    pub font_open: bool,
    pub fonts: Vec<super::font_panel::FontChoice>,
    pub fonts_loaded: bool,
    pub font_search: String,
    pub text_error: String,
}
pub(super) use aetherflow_headless::text::outlined_text;
#[derive(Clone,Debug,Default,serde::Serialize)]
pub(super) struct TextBuildTiming {
    pub outline_ms:f64,
    pub managed_svg_ms:f64,
}
pub(super) fn build_text(
    original: &Document,
    draft: &TextDraft,
    directory: &std::path::Path,
    frame: i64,
) -> Result<(Document, String, Option<String>), String> {
    let mut timing=TextBuildTiming::default();
    build_text_timed(original,draft,directory,frame,&mut timing)
}
pub(super) fn build_text_timed(
    original:&Document,draft:&TextDraft,directory:&std::path::Path,frame:i64,
    timing:&mut TextBuildTiming,
)->Result<(Document,String,Option<String>),String>{
    let mut doc = original.clone();
    let id = build_text_asset_timed(&mut doc, draft, directory,timing)?;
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
    let mut timing=TextBuildTiming::default();
    build_text_asset_timed(doc,draft,directory,&mut timing)
}
fn build_text_asset_timed(doc:&mut Document,draft:&TextDraft,directory:&std::path::Path,timing:&mut TextBuildTiming)->Result<String,String>{
    let start=Instant::now();
    let (svg,size)=aetherflow_headless::text::outlined_text_with_size(draft,doc.composition().width,doc.composition().height)?;
    timing.outline_ms=start.elapsed().as_secs_f64()*1000.;
    let start=Instant::now();
    // Already validated/generated outlined SVG. Publish directly to a new,
    // immutable managed asset instead of writing, reparsing, and copying an
    // intermediate SVG through the arbitrary external-media import path.
    std::fs::create_dir_all(directory).map_err(|e|e.to_string())?;
    let id=draft.source.clone().unwrap_or_else(||editor::unique_layer_id(doc));
    let path=directory.join(format!("text-{}.svg",uuid::Uuid::new_v4()));
    storage::publish_generated_text(&path,svg.as_bytes()).map_err(|e|e.to_string())?;
    let path=path.canonicalize().map_err(|e|e.to_string())?;
    timing.managed_svg_ms=start.elapsed().as_secs_f64()*1000.;
    let mut item=ProjectItem{
        id:id.clone(),name:String::new(),kind:"text".into(),size,color_linear:[1.;4],
        path:Some(path.display().to_string()),duration:None,shape:None,primitive:None,path_geometry:None,
    };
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
    if !draft.gap_adjustments.is_empty() { editor::feature(doc, aetherflow_headless::text::GAP_FEATURE); }
    if !draft.baseline_offsets.is_empty(){editor::feature(doc,aetherflow_headless::text::BASELINE_FEATURE);}
    if !draft.synthesis.is_default(){editor::feature(doc,aetherflow_headless::text::SYNTHESIS_FEATURE);}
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
        let snapshot=self.session.snapshot();
        let selected=self.selected_ids();
        let doc=&snapshot.document;
        if let Err(e)=precompose_selection_indices(doc,&selected) {
            self.status=e;
            return;
        }
        self.playing=false;
        self.authoring.precompose=Some(PrecomposeDraft {
            session:snapshot.session_id,
            revision:snapshot.revision,
            parent:doc.composition().id.clone(),
            name:suggest_precompose_name(doc,&selected),
            selected,
            open_result:false,
            focus:true,
            error:String::new(),
        });
    }
    pub(super) fn precompose_dialog(&mut self,ctx:&egui::Context) {
        let Some(mut draft)=self.authoring.precompose.take() else {return};
        // Read modal keys before TextEdit can consume Return or the document
        // receives an ordinary timeline/viewport command.
        let (enter,escape)=ctx.input_mut(|i| (
            i.consume_key(egui::Modifiers::NONE,egui::Key::Enter),
            i.consume_key(egui::Modifiers::NONE,egui::Key::Escape),
        ));
        let mut keep=true;
        let modal=egui::Modal::new(egui::Id::new("precompose-selected-layers")).show(ctx,|ui|{
            ui.set_width(430.);
            ui.heading("Pre-compose");
            ui.label(format!("{} selected layer{}",draft.selected.len(),if draft.selected.len()==1{""}else{"s"}));
            let field=ui.id().with("precompose-name");
            icons::property_row(ui,"Composition Name",|ui|{
                if draft.focus {
                    let mut state=egui::TextEdit::load_state(ui.ctx(),field).unwrap_or_default();
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(draft.name.chars().count())
                    )));
                    state.store(ui.ctx(),field);
                    ui.memory_mut(|memory|memory.request_focus(field));
                    draft.focus=false;
                }
                ui.add_sized([ui.available_width(),22.],egui::TextEdit::singleline(&mut draft.name).id(field).char_limit(256));
            });
            ui.separator();
            ui.label("Move all attributes into the new composition");
            ui.small("Transforms, keys, effects and eligible linked layers stay editable inside it.");
            ui.checkbox(&mut draft.open_result,"Open resulting composition");
            if !draft.error.is_empty(){ui.colored_label(Color32::LIGHT_RED,&draft.error);}
            let (confirm,cancel)=super::settings_dialog_actions(ui,true);
            if escape||cancel {
                keep=false;
            } else if enter||confirm {
                match self.commit_precompose_dialog(&draft){
                    Ok(())=>keep=false,
                    Err(error)=>draft.error=error,
                }
            }
        });
        keep&=!modal.should_close();
        if keep {self.authoring.precompose=Some(draft);}
    }
    fn commit_precompose_dialog(&mut self,draft:&PrecomposeDraft)->Result<(),String>{
        if self.session.session_id()!=draft.session || self.session.revision()!=draft.revision
            || self.session.document().composition().id!=draft.parent {
            return Err("Project changed. Cancel this dialog and select the layers again.".into());
        }
        let doc=self.session.snapshot().document;
        let (id,Command::ReplaceDocument{document:mut next})=precompose_named(&doc,&draft.selected,&draft.name)? else{unreachable!()};
        let source=next.composition().layers.iter().find(|l|l.id==id).and_then(|l|l.source.clone()).ok_or("Pre-compose source missing")?;
        if draft.open_result {
            // Open the child in the same creation transaction. History
            // preserves a surviving active composition, so Undo removes
            // the child and Redo restores its content without stealing focus.
            next.active_composition=Some(source.clone());
        }
        next.validate().map_err(|e|e.to_string())?;
        let revision=self.session.revision();
        self.sync_comp_tabs();
        self.ux.comp_frames.insert(draft.parent.clone(),self.frame);
        self.apply(vec![Command::ReplaceDocument{document:next}]);
        if self.session.revision()==revision {
            return Err(self.status.clone());
        }
        self.sync_comp_tabs();
        if draft.open_result {
            let layer=self.session.document().composition().layer_order.last().cloned();
            if let Some(layer)=layer {self.select_layer(&layer);}
            self.alpha.item_view=false;
            self.requested=None;
            self.shown=None;
        }else{
            self.select_layer(&id);
        }
        self.project_selection=source.clone();
        if let Ok(folders)=aetherflow_headless::project_folders::project_folders(self.session.document()){
            let mut folder=folders.memberships.get(&source);
            while let Some(id)=folder {
                self.ux.closed_folders.remove(id);
                folder=folders.folders.iter().find(|f|&f.id==id).and_then(|f|f.parent.as_ref());
            }
        }
        // Keep existing compatible filters, otherwise reveal the created
        // composition rather than leaving the selected item invisibly filtered.
        if !self.alpha.project_filter.is_empty() && self.alpha.project_filter!="Compositions" {
            self.alpha.project_filter="Compositions".into();
        }
        if !draft.name.to_lowercase().contains(&self.alpha.project_search.trim().to_lowercase()) {
            self.alpha.project_search.clear();
        }
        self.ux.reveal_generated=Some((self.session.session_id(),source));
        self.status="Selected layers moved into a pre-composition · Cmd+Z to undo".into();
        Ok(())
    }
    /// Secondary curve strips are independently scaled and share the same time
    /// ruler. Clicking a strip/key makes that curve the editable focus; there
    /// is never a mixed-unit value axis or ambiguous handle hit test.
    fn graph_compare_strips(&mut self, ui: &mut egui::Ui, layer: &Layer, active: &Track,
        doc: &Document, target: key_selection::TrackTarget, active_axis: usize) {
        let (start, span)=self.timeline_view(doc);
        let fps=doc.composition().fps.seconds();
        let is_effect=target!=key_selection::TrackTarget::Layer;
        let height=(ui.available_height()*0.38).max(34.).min(158.);
        let mut chosen=None;
        egui::ScrollArea::vertical().id_salt("value_curve_comparison").max_height(height).show(ui, |ui|{
            for track in &layer.tracks {
                let count=if track.keys[0].value.is_array() {2} else if track.keys[0].value.is_number(){1}else{0};
                for axis in 0..count {
                    if track.property==active.property && (count==1 || axis==active_axis) {continue;}
                    let component=|v:&serde_json::Value| v.as_f64().or_else(||v.get(axis)?.as_f64()).unwrap_or(0.)*graph_speed::display_scale(&track.property,is_effect);
                    let samples:Vec<_>=(0..=100).filter_map(|i|{
                        let frame=start+span*i as f64/100.;
                        let time=Time::new((frame/fps*1e6).round() as i64,1_000_000).ok()?;
                        let value=if is_effect {evaluate::sample(track,time).ok()?}else{evaluate::value(layer,&track.property,time).ok()?};
                        Some((frame,component(&value)))
                    }).collect();
                    let mut lo=track.keys.iter().map(|k|component(&k.value)).chain(samples.iter().map(|(_,v)|*v)).fold(f64::INFINITY,f64::min);
                    let mut hi=track.keys.iter().map(|k|component(&k.value)).chain(samples.iter().map(|(_,v)|*v)).fold(f64::NEG_INFINITY,f64::max);
                    let pad=((hi-lo)*0.1).max(0.01); lo-=pad; hi+=pad;
                    let (rect,r)=ui.allocate_exact_size(egui::vec2(ui.available_width(),56.),egui::Sense::click());
                    let plot=rect.shrink2(egui::vec2(0.,3.));
                    let screen=|frame:f64,value:f64|egui::pos2(plot.left()+plot.width()*((frame-start)/span) as f32,plot.bottom()-plot.height()*((value-lo)/(hi-lo)) as f32);
                    let p=ui.painter().with_clip_rect(plot);
                    p.rect_filled(rect,2.,Color32::from_rgb(25,29,35));
                    let color=graph_multi::channel_color(&track.property,axis);
                    if samples.len()>1 {p.add(egui::Shape::line(samples.iter().map(|(f,v)|screen(*f,*v)).collect(),egui::Stroke::new(1.3,color)));}
                    for (_ki,k) in track.keys.iter().enumerate() {
                        let point=screen(k.time.seconds()*fps,component(&k.value));
                        #[cfg(test)]
                        ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("compare-key",&track.property,axis,_ki)),point));
                        let id=key_selection::target_key_id(&layer.id,target.clone(),&track.property,k.time);
                        p.circle_filled(point,3.,if self.authoring.selected_keys.contains(&id){Color32::WHITE}else{color});
                    }
                    let label=aetherflow_headless::mask_animation::property_label(layer,&track.property);
                    p.text(plot.left_top()+Vec2::new(5.,1.),egui::Align2::LEFT_TOP,
                        if count==2 {format!("{label} {}  [{lo:.2}, {hi:.2}]",if axis==0{"X"}else{"Y"})}else{format!("{label}  [{lo:.2}, {hi:.2}]")},
                        egui::FontId::proportional(11.),color);
                    if r.clicked() {
                        let key=r.interact_pointer_pos().and_then(|pos|track.keys.iter().filter(|k|screen(k.time.seconds()*fps,component(&k.value)).distance(pos)<9.).min_by(|a,b|{
                            screen(a.time.seconds()*fps,component(&a.value)).distance(pos).total_cmp(&screen(b.time.seconds()*fps,component(&b.value)).distance(pos))
                        })).map(|k|k.time);
                        chosen=Some((track.property.clone(),axis,key));
                    }
                }
            }
        });
        if let Some((property,axis,key))=chosen {
            self.authoring.graph_property=property.clone();
            self.authoring.graph_axis=axis;
            self.authoring.graph_value_range=None;
            self.authoring.tangent_drag=None;
            self.authoring.graph_drag=None;
            self.authoring.graph_scrub=false;
            if let Some(time)=key {
                let mods=ui.input(|i|i.modifiers);
                match target {
                    key_selection::TrackTarget::Layer=>self.select_key(&layer.id,&property,time,mods),
                    key_selection::TrackTarget::Effect(index)=>self.select_effect_key(&layer.id,index,&property,time,mods),
                }
            }
            ui.ctx().request_repaint();
        }
    }
    pub(super) fn graph_editor(&mut self, ui: &mut egui::Ui, doc: &Document) {
        let Some(mut layer) = self.layer() else {
            ui.label("Select an animated layer");
            return;
        };
        let before = self.session.revision();
        let fitted = self.graph_controls(ui, &layer);
        if self.session.revision() != before { ui.ctx().request_repaint(); return; }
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
            layer.tracks = effect.animation.values().cloned().collect();
        } else {
            layer = aetherflow_headless::modifiers::edit_layer(&layer);
            layer.tracks.retain(|track| {
                track.property!=aetherflow_headless::text_animation::PROPERTY && aetherflow_headless::mask_animation::address(&track.property)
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
        if self.graph_selected_curves(ui,doc,&layer,&target){return;}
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
        let mut minimum = min;
        let mut maximum = max;
        if target == key_selection::TrackTarget::Layer && aetherflow_headless::document::permits_value_overshoot(&track.property) {
            for pair in track.keys.windows(2) {
                for n in [0, 1] {
                    let a=component(&pair[n].value); let b=component(&pair[1-n].value);
                    let handles=pair[n].tangents.unwrap_or_default();
                    let weight=if n==0 { handles.outgoing[1] } else {handles.incoming[1]};
                    let value=a+(b-a)*weight;
                    minimum=minimum.min(value); maximum=maximum.max(value);
                }
            }
            if self.authoring.graph_overshoot {
                let extra=(max-min).max(0.1)*0.75;
                minimum=minimum.min(min-extra); maximum=maximum.max(max+extra);
            }
        }
        let pad = ((max - min) * 0.15).max(0.1);
        let (mut low, mut high) = metadata_bounds
            .filter(|(low, high)| low.is_finite() && high.is_finite() && low < high)
            .unwrap_or((minimum - pad, maximum + pad));
        if speed {
            (low, high) = graph_rate_bounds(&track, rate_scale, visible_start, visible_end);
        }
        if let Some(bounds) = self.authoring.graph_value_range {
            (low, high) = (bounds[0], bounds[1]);
        }
        if self.authoring.graph_compare {
            self.graph_compare_strips(ui, &layer, &track, doc, target.clone(), axis);
            if self.authoring.graph_property != track.property || self.authoring.graph_axis != axis { return; }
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
        if response.secondary_clicked() {
            if let Some((id, _)) = response.interact_pointer_pos().and_then(|pos| {
                key_hits.iter().find(|(_, rect)| rect.contains(pos))
            }) {
                let time = Time::new(id.time_num, id.time_den).ok();
                if let Some(time) = time {
                    match id.target {
                        key_selection::TrackTarget::Layer => self.select_key(
                            &id.layer, &id.property, time, egui::Modifiers::NONE),
                        key_selection::TrackTarget::Effect(index) => self.select_effect_key(
                            &id.layer, index, &id.property, time, egui::Modifiers::NONE),
                    }
                }
            }
        }
        response.context_menu(|ui| {
            ui.add_enabled_ui(!self.authoring.selected_keys.is_empty(), |ui| self.key_ease_menu(ui));
        });
        let handle_hits=if speed{vec![]}else{graph_tangents::handle_points(&track,axis,fps,value_scale,&to_screen,&layer.id,target.clone()).into_iter()
            .filter(|(_,_,_,p)|plot.intersect(ui.clip_rect()).contains(*p))
            .map(|(id,_,_,p)|(id,Rect::from_center_size(p,Vec2::splat(9.)))).collect::<Vec<_>>()};
        if ui.input(|i|i.pointer.primary_pressed())&&!tangent_busy&&self.authoring.graph_marquee.is_none()&&response.contains_pointer(){
            if let Some(pos)=ui.input(|i|i.pointer.interact_pos()).filter(|p|plot.intersect(ui.clip_rect()).contains(*p)){
                if let Some((_,key))=track.keys.iter().enumerate().filter(|(index,_)|key_point(&track,*index).distance(pos)<10.).min_by(|(a,_),(b,_)|key_point(&track,*a).distance(pos).total_cmp(&key_point(&track,*b).distance(pos))){
                    let mods=ui.input(|i|i.modifiers);let id=key_selection::target_key_id(&layer.id,target.clone(),&track.property,key.time);
                    if !mods.shift&&!mods.command&&!self.authoring.selected_keys.contains(&id){self.authoring.graph_handles.clear();}
                    match target{
                        key_selection::TrackTarget::Layer=>self.select_key(&layer.id,&track.property,key.time,mods),
                        key_selection::TrackTarget::Effect(index)=>self.select_effect_key(&layer.id,index,&track.property,key.time,mods),
                    }
                }else{self.begin_graph_marquee(ui,&layer,pos);}
            }
        }
        let marquee_busy=self.update_graph_marquee(ui,&layer,plot,&key_hits,&handle_hits,[view_start,view_span]);
        if marquee_busy{self.authoring.graph_scrub=false;self.authoring.graph_drag=None;}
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
        let mut moved_handle_preview=None;
        if response.drag_started() && !marquee_busy && !tangent_busy && !self.authoring.graph_scrub
        {
            if let Some(pos) = ui.input(|i| i.pointer.press_origin()) {
                if let Some((index, _)) = track
                    .keys
                    .iter()
                    .enumerate()
                    .find(|(index,k)| key_point(&track, *index).distance(pos) < 10. && self.authoring.selected_keys.contains(&key_selection::target_key_id(&layer.id,target.clone(),&track.property,k.time)))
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
                let selected=self.authoring.selected_keys.iter().filter(|k|k.layer==layer.id&&k.target==target&&k.property==track.property).cloned().collect::<BTreeSet<_>>();
                if let Ok((candidate, selection)) = key_selection::moved_graph_keys(
                    doc,&selected,delta,value_change,(&layer.id,target.clone()),
                ) {
                    preview_selection = selection.clone();
                    moved_handle_preview=Some(graph_tangents::moved_handle_selection(&self.authoring.graph_handles,&selected,&selection));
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
                    if response.drag_stopped() && !ui.input(|i|i.key_pressed(egui::Key::Escape)||!i.focused) && candidate!=*doc{
                        let handles=self.authoring.graph_handles.clone();let mut keys=self.authoring.selected_keys.clone();
                        for id in &selected{keys.remove(id);}keys.extend(selection.iter().cloned());
                        self.apply(vec![Command::ReplaceDocument{document:candidate}]);self.authoring.selected_keys=keys;
                        self.authoring.graph_handles=graph_tangents::moved_handle_selection(&handles,&selected,&selection);
                        self.authoring.graph_handle_revision=Some(self.session.revision());
                        if matches!(&target,key_selection::TrackTarget::Effect(_)){self.rebind_effect_key_revision();}
                    }
                }
                if response.drag_stopped(){self.authoring.graph_drag=None;}
            }
        }

        if ui.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused) {
            self.authoring.graph_drag = None;
        }
        let color=graph_multi::channel_color(&track.property,axis);
        let stroke = egui::Stroke::new(1.5,color);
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
            let mut preview_layer = layer.clone();
            if let Some(t) = preview_layer.tracks.iter_mut().find(|t| t.property == preview_track.property) {
                *t = preview_track.clone();
            }
            let points: Vec<_> = (0..=150)
                .filter_map(|i| {
                    let frame = view_start + view_span * i as f64 / 150.;
                    let time = Time::new(
                        (frame / doc.composition().fps.seconds() * 1e6).round() as i64,
                        1_000_000,
                    )
                    .ok()?;
                    let value = if target == key_selection::TrackTarget::Layer {
                        evaluate::value(&preview_layer, &track.property, time).ok()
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
        if self.authoring.graph_drag.is_some()||moved_handle_preview.is_some(){
            let handles=moved_handle_preview.as_ref().unwrap_or(&self.authoring.graph_handles);
            for (id,_,a,b) in graph_tangents::handle_points(&preview_track,axis,fps,value_scale,&to_screen,&layer.id,target.clone()){
                if !plot.contains(b){continue;}
                let selected=handles.contains(&id);let selected_key=preview_selection.contains(&id.key);
                let stroke_color=if selected||selected_key{color}else{color.gamma_multiply(0.5)};
                ui.painter().with_clip_rect(plot).line_segment([a,b],egui::Stroke::new(1.,stroke_color));
                ui.painter().with_clip_rect(plot).circle(b,if selected{5.}else{4.},if selected{Color32::WHITE}else{Color32::TRANSPARENT},egui::Stroke::new(1.5,stroke_color));
            }
        }
        for (key_index, key) in preview_track.keys.iter().enumerate() {
            let point = key_point(&preview_track, key_index);
            if !plot.contains(point) {
                continue;
            }
            ui.painter().with_clip_rect(plot).circle(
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
                    color
                },
                egui::Stroke::new(1.,color),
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

fn precompose_selection_indices(
    doc: &Document,
    ids: &BTreeSet<String>,
) -> Result<Vec<usize>, String> {
    let parent = doc.composition();
    let timeline_bridges = aetherflow_headless::workflows::timeline_bridges(doc)?;
    if timeline_bridges
        .bridges
        .iter()
        .any(|bridge| bridge.target_composition == parent.id && (ids.contains(&bridge.layer_id)||bridge.native_spatial_members.iter().any(|m|ids.contains(&m.layer))||bridge.native_lights.iter().any(|m|ids.contains(&m.layer))))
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
    if indices.is_empty() || indices.len()!=ids.len() {
        return Err("Select existing layers in the active composition to pre-compose".into());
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
    // An adjustment reads the already-composited lower backdrop; a child
    // cannot see parent layers below its insertion point. Require the
    // entire lower stack whenever any selected adjustment is present.
    if indices[0]>0 && parent.layers.iter().any(|l|ids.contains(&l.id)&&l.kind=="adjustment"){
        return Err("Include every layer beneath the selected adjustment so its backdrop remains intact".into());
    }
    // Solo is a composition-wide visibility scope, not just a layer toggle.
    if parent.layers.iter().any(|l|l.solo) {
        return Err("Turn off Solo before pre-composing to preserve composition visibility".into());
    }
    // Group-level temporal sampling can change how two separately moving
    // overlapping layers combine. Avoid silently changing that result.
    if parent.motion_blur.enabled && parent.layers.iter().any(|l|l.motion_blur&&l.visible) {
        return Err("Turn off composition Motion Blur before pre-composing; grouped temporal sampling is not yet qualified".into());
    }
    if aetherflow_headless::node_graph::get(doc).is_some_and(|g|g.enabled) {
        return Err("Disable the active composition node graph before pre-composing; graph ownership remapping is not yet supported".into());
    }
    Ok(indices)
}
fn suggest_precompose_name(doc:&Document,ids:&BTreeSet<String>)->String{
    let parent=doc.composition();
    let base=if ids.len()==1 {
        parent.layers.iter().find(|l|ids.contains(&l.id)).map(|l|l.name.as_str()).unwrap_or(&parent.name)
    }else{&parent.name};
    let stem:String=base.chars().take(235).collect();
    let first=format!("{stem} Pre-comp");
    if !doc.compositions.iter().any(|c|c.name==first){return first;}
    (2..).map(|n|format!("{stem} Pre-comp {n}"))
        .find(|name|!doc.compositions.iter().any(|c|c.name==*name)).expect("Composition count is bounded")
}
pub(super) fn precompose(doc:&Document,ids:&BTreeSet<String>)->Result<(String,Command),String>{
    precompose_named(doc,ids,&suggest_precompose_name(doc,ids))
}
fn precompose_named(doc:&Document,ids:&BTreeSet<String>,name:&str)->Result<(String,Command),String>{
    let name=name.trim();
    if name.is_empty() || name.chars().count()>256 || name.chars().any(char::is_control) {
        return Err("Enter a composition name of 1–256 characters".into());
    }
    let indices=precompose_selection_indices(doc,ids)?;
    let parent=doc.composition();
    let mut next = doc.clone();
    let mut comp = parent.clone();
    comp.id = editor::unique_layer_id(&next);
    comp.name = name.to_owned();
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
    // A new precomp is a genuine project composition definition. Preserve
    // the parent's folder placement without altering other memberships.
    let mut folders=aetherflow_headless::project_folders::project_folders(&next)?;
    if let Some(folder)=folders.memberships.get(&parent.id).cloned() {
        if folders.folders.iter().any(|f|f.id==folder) {
            folders.memberships.insert(source.clone(),folder);
            aetherflow_headless::project_folders::store_project_folders(&mut next,&folders)?;
        }
    }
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
            feather_y: None,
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
            feather_y: None,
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
    fn value_graph_native_split_and_compare_curves_focus_without_cross_edits() {
        let mut s=studio();
        let doc=editor::demo();
        let id=doc.composition().layers[1].id.clone();
        s.replace_project(doc);s.select_layer(&id);
        s.authoring.graph_property="position".into();s.authoring.graph_axis=0;
        let before=s.session.snapshot().document;
        let ctx=egui::Context::default();
        let paint=|s:&mut Studio,events|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,600.))),events,..Default::default()}, |ui|{
                let doc=s.session.snapshot().document;s.graph_editor(ui,&doc);
            });
            out.textures_delta.clear();out
        };
        let position=|out:&egui::FullOutput,wanted:&str| out.shapes.iter().find_map(|shape|
            match &shape.shape{egui::Shape::Text(t) if t.galley.text().starts_with(wanted)=>Some(t.pos+t.galley.size()*0.5),_=>None});
        let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        paint(&mut s,vec![]);
        let out=paint(&mut s,vec![]);
        let pos=position(&out,"Separate Dimensions").expect("explicit native split action");
        for pressed in [true,false]{paint(&mut s,vec![egui::Event::PointerMoved(pos),button(pos,pressed)]);}
        assert!(s.authoring.graph_compare);
        assert_eq!(s.authoring.graph_property,"positionX");
        let split=s.session.snapshot().document;
        assert_ne!(split,before);assert_eq!(s.layer().unwrap().tracks.iter().filter(|t|t.property=="positionX"||t.property=="positionY").count(),2);
        let out=paint(&mut s,vec![]);
        let pos=position(&out,"positionY  [").expect("independently scaled comparison strip");
        for pressed in [true,false]{paint(&mut s,vec![egui::Event::PointerMoved(pos),button(pos,pressed)]);}
        assert_eq!(s.authoring.graph_property,"positionY");
        assert_eq!(s.session.snapshot().document,split,"focus is not a document edit");
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.snapshot().document,before);
    }

    #[test]
    fn actual_compare_pointer_shift_keeps_two_distinct_curves() {
        let mut s=studio();
        let mut doc=editor::demo();let id=doc.composition().layers[1].id.clone();
        let layer=&mut doc.composition_mut().layers[1];
        aetherflow_headless::channels::split(layer,"position").unwrap();
        editor::feature(&mut doc,"separate-dimensions.v1");
        editor::feature(&mut doc,"transform-2d.v1");
        s.replace_project(doc);s.select_layer(&id);
        s.authoring.graph_property="positionX".into();s.authoring.graph_compare=true;
        let ctx=egui::Context::default();
        let paint=|s:&mut Studio,mut events:Vec<egui::Event>,mods|{
            events.insert(0,egui::Event::ModifiersChanged(mods));
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1100.,800.))),events,..Default::default()}, |ui|{
                let doc=s.session.snapshot().document;s.graph_editor(ui,&doc);
            });out.textures_delta.clear();
        };
        let point=|property:&str|ctx.data_mut(|d|d.get_temp::<egui::Pos2>(egui::Id::new(("compare-key",property,0usize,1usize)))).expect("actual drawn comparison key");
        let tap=|s:&mut Studio,p:egui::Pos2,mods|{
            for pressed in [true,false]{paint(s,vec![egui::Event::PointerMoved(p),egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed,modifiers:mods}],mods);}
        };
        paint(&mut s,vec![],egui::Modifiers::NONE);paint(&mut s,vec![],egui::Modifiers::NONE);
        let before=s.session.snapshot().document;let rev=s.session.revision();
        tap(&mut s,point("positionY"),egui::Modifiers::NONE);
        assert_eq!(s.authoring.selected_keys.len(),1);
        paint(&mut s,vec![],egui::Modifiers::NONE);
        tap(&mut s,point("positionX"),egui::Modifiers::SHIFT);
        assert_eq!(s.authoring.selected_keys.len(),2,"Shift compare click must retain previously selected key");
        assert!(s.authoring.selected_keys.iter().any(|k|k.property=="positionX"));
        assert!(s.authoring.selected_keys.iter().any(|k|k.property=="positionY"));
        assert_eq!(s.session.revision(),rev);assert_eq!(s.session.snapshot().document,before);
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
    fn retired_speed_view_defaults_to_value_without_document_mutation() {
        let mut s = studio();
        let doc = s.session.snapshot().document;
        let id = doc.composition().layers.iter().find(|layer| !layer.tracks.is_empty()).unwrap().id.clone();
        s.select_layer(&id);
        let before = s.session.snapshot();
        s.authoring.graph_speed = true;
        s.authoring.graph_value_range = Some([1000., 2000.]);
        let ctx = egui::Context::default();
        graph_frame(&mut s, &ctx, vec![]);
        let mut output = ctx.run_ui(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(700.,400.))),
            ..Default::default()
        }, |ui| {
            let doc = s.session.snapshot().document;
            s.graph_editor(ui, &doc);
        });
        let labels: Vec<_> = output.shapes.iter().filter_map(|shape| {
            if let egui::Shape::Text(text) = &shape.shape { Some(text.galley.text()) } else { None }
        }).collect();
        assert!(labels.contains(&"Value Graph"));
        assert!(!labels.contains(&"Speed"));
        output.textures_delta.clear();
        assert!(!s.authoring.graph_speed);
        assert!(s.authoring.graph_value_range.is_none());
        assert_eq!(s.session.snapshot().document, before.document);
        assert_eq!(s.session.revision(), before.revision);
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
    fn precompose_modal_frame(s:&mut Studio,ctx:&egui::Context,events:Vec<egui::Event>){
        let mut output=ctx.run_ui(egui::RawInput {
            screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(700.,400.))),
            events,..Default::default()
        },|_ui| s.precompose_dialog(ctx));
        output.textures_delta.clear();
    }
    fn key_event(key:egui::Key)->egui::Event{
        egui::Event::Key{key,physical_key:Some(key),pressed:true,repeat:false,modifiers:egui::Modifiers::NONE}
    }
    #[test]
    fn precompose_dialog_enter_escape_name_open_result_and_single_undo(){
        let mut doc=editor::demo();
        let parent=doc.composition().id.clone();
        let folders=aetherflow_headless::project_folders::ProjectFolders {
            version:1,
            folders:vec![aetherflow_headless::project_folders::ProjectFolder{id:"artist-folder".into(),name:"Scene".into(),parent:None}],
            memberships:BTreeMap::from([(parent.clone(),"artist-folder".into())]),
            layer_items:BTreeSet::new(),
        };
        aetherflow_headless::project_folders::store_project_folders(&mut doc,&folders).unwrap();
        let mut s=studio();
        s.session=Session::new(doc.clone()).unwrap();
        s.select_layer("solid-red");
        s.sync_fields();
        let ctx=egui::Context::default();
        let revision=s.session.revision();
        s.precompose_selection();
        assert!(s.document_dialog_open());
        assert_eq!(s.session.revision(),revision);
        assert!(s.authoring.precompose.as_ref().unwrap().name.contains("Moving violet"));
        precompose_modal_frame(&mut s,&ctx,vec![]);
        precompose_modal_frame(&mut s,&ctx,vec![key_event(egui::Key::Escape)]);
        assert!(s.authoring.precompose.is_none());
        assert_eq!(s.session.document(),&doc);
        assert_eq!(s.session.revision(),revision);

        s.precompose_selection();
        // Simulate typing in the initially focused name field: the suggested
        // name is selected, so the typed name replaces rather than appends.
        precompose_modal_frame(&mut s,&ctx,vec![]);
        precompose_modal_frame(&mut s,&ctx,vec![egui::Event::Text("Editorial nested".into())]);
        assert_eq!(s.authoring.precompose.as_ref().unwrap().name,"Editorial nested");
        s.authoring.precompose.as_mut().unwrap().open_result=true;
        precompose_modal_frame(&mut s,&ctx,vec![key_event(egui::Key::Enter)]);
        assert!(s.authoring.precompose.is_none(),"{}",s.status);
        assert_eq!(s.session.revision(),revision+1);
        let nested=s.session.snapshot().document;
        let child=nested.composition();
        assert_eq!(child.name,"Editorial nested");
        assert_eq!(child.layer_order,vec!["solid-red"]);
        assert_eq!(child.layers[0],doc.composition().layers[1]);
        assert!(nested.compositions.iter().find(|c|c.id==parent).unwrap().layers.iter().any(|l|l.source.as_deref()==Some(child.id.as_str())));
        assert_eq!(s.project_selection,child.id);
        assert_eq!(aetherflow_headless::project_folders::project_folders(&nested).unwrap().memberships.get(&child.id),Some(&"artist-folder".to_owned()));
        assert!(s.ux.open_comps.contains(&parent)&&s.ux.open_comps.contains(&child.id));
        s.history(false);
        assert_eq!(s.session.document(),&doc);
        s.history(true);
        // Redo restores all authored content while keeping the currently
        // surviving parent selected, per the shared Session history contract.
        let mut redone=nested.clone();redone.active_composition=Some(parent.clone());
        assert_eq!(s.session.document(),&redone);
        assert!(s.session.document().compositions.iter().any(|c|c.id==child.id));
        let reopened=Document::parse(&redone.serialize().unwrap()).unwrap();
        assert_eq!(reopened,redone);
    }
    #[test]
    fn precompose_stale_draft_and_unsafe_backdrop_are_refused(){
        let mut doc=editor::demo();
        let mut adjustment=doc.composition().layers[0].clone();
        adjustment.kind="adjustment".into();
        adjustment.id="adjustment".into();
        adjustment.name="Adjustment".into();
        doc.composition_mut().layers.push(adjustment);
        doc.composition_mut().layer_order.push("adjustment".into());
        editor::feature(&mut doc,"adjustment-layers.v1");
        doc.validate().unwrap();
        let before=doc.clone();
        assert!(precompose(&doc,&BTreeSet::from(["adjustment".into()])).unwrap_err().contains("beneath"));
        assert!(precompose(&doc,&BTreeSet::from(["solid-red".into(),"adjustment".into()])).unwrap_err().contains("beneath"));
        assert_eq!(doc,before);
        assert!(precompose(&doc,&doc.composition().layer_order.iter().cloned().collect()).is_ok());
        let mut s=studio();
        s.session=Session::new(doc.clone()).unwrap();
        s.select_layer("solid-red");
        s.sync_fields();
        s.precompose_selection();
        let draft=s.authoring.precompose.take().unwrap();
        s.session.apply(s.session.revision(),&[Command::RenameLayer{composition:doc.composition().id.clone(),layer:"solid-red".into(),name:"Changed elsewhere".into()}]).unwrap();
        let changed=s.session.snapshot().document;
        assert!(s.commit_precompose_dialog(&draft).unwrap_err().contains("Project changed"));
        assert_eq!(s.session.document(),&changed);
    }
    #[test]
    fn named_single_precomp_preserves_partial_stack_pixels_and_source_ids(){
        let mut doc=editor::demo();
        doc.composition_mut().width=320;
        doc.composition_mut().height=180;
        let selected=BTreeSet::from(["solid-red".into()]);
        let (id,Command::ReplaceDocument{document:nested})=precompose_named(&doc,&selected,"Named motion").unwrap() else{panic!()};
        let parent=nested.composition();
        assert_eq!(parent.layer_order,vec!["solid-blue".to_owned(),id.clone()]);
        let source=parent.layers.iter().find(|l|l.id==id).unwrap().source.as_ref().unwrap();
        assert_eq!(nested.compositions.iter().find(|c|&c.id==source).unwrap().layers[0],doc.composition().layers[1]);
        for frame in [0,12,24] {
            assert_eq!(render::at_frame(&doc,frame).unwrap().pixels,render::at_frame(&nested,frame).unwrap().pixels);
        }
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
