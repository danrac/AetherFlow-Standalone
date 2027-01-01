use super::*;
pub fn defaults() -> [f32; 5] {
    [170., 180., 125., 95., 220.]
}
pub(super) fn cell<R>(ui: &mut egui::Ui, width: f32, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let (r, _) = ui.allocate_exact_size(egui::vec2(width, ROW_HEIGHT), egui::Sense::hover());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("column", r.left().to_bits(), r.top().to_bits()))
            .max_rect(r.shrink2(egui::vec2(2., 0.)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.set_clip_rect(r.intersect(ui.clip_rect()));
    ui.painter().vline(
        r.right(),
        r.y_range(),
        egui::Stroke::new(1., Color32::from_rgb(48, 55, 67)),
    );
    child.spacing_mut().item_spacing.x = 2.;
    child.spacing_mut().interact_size.y = ROW_HEIGHT;
    body(&mut child)
}
pub(super) const ROW_HEIGHT: f32 = 20.;

#[derive(Clone, Copy)]
pub(super) struct Columns {
    pub av: f32,
    pub layer: f32,
    pub switches: f32,
    pub mode: f32,
    pub matte: f32,
    pub parent: f32,
}

impl Columns {
    pub(super) fn fitting(
        width: f32,
        preferred: [f32; 5],
        switches: f32,
        show_modes: bool,
    ) -> Self {
        let av = 44.;
        let switches = switches.clamp(44., 70.);
        let [mode, matte, parent] = if show_modes {
            let min = [90., 132., 112.];
            let desired = [preferred[3], preferred[4], preferred[2]];
            let extra = desired.map(|w|w.max(0.)).into_iter().zip(min)
                .map(|(w,m)|(w-m).max(0.)).collect::<Vec<_>>();
            let spare = (width-av-switches-156.-min.iter().sum::<f32>()).max(0.);
            let factor = (spare/extra.iter().sum::<f32>().max(1.)).min(1.);
            [min[0]+(extra[0]*factor).floor(),min[1]+(extra[1]*factor).floor(),min[2]+(extra[2]*factor).floor()]
        } else {
            [0.; 3]
        };
        Self { av, layer: (width-av-switches-mode-matte-parent).max(156.),
            switches, mode, matte, parent }
    }
    pub(super) fn min_width(switches:f32,show_modes:bool)->f32 {
        // Property controls also need room for the full animation gutter and
        // editable values even when optional columns are hidden.
        (44.+switches.clamp(44.,70.)+156.+if show_modes {334.}else{0.}).max(340.)

    }
}

fn header_band(ui: &egui::Ui, rect: Rect, title: &str) {
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(11.),
        Color32::from_rgb(174, 185, 201),
    );
}

pub(super) fn switch(
    ui: &mut egui::Ui,
    icon: icons::Icon,
    active: bool,
    tip: &str,
) -> egui::Response {
    switch_with_sense(ui,icon,active,tip,egui::Sense::click())
}
pub(super) fn visibility_switch(ui:&mut egui::Ui,active:bool)->egui::Response{
    switch_with_sense(ui,if active {icons::Icon::Eye}else{icons::Icon::EyeOff},active,
        if active {"Hide layer · drag down/up to hide more"}else{"Show layer · drag down/up to show more"},
        egui::Sense::click_and_drag())
}
pub(super) fn switch_with_sense(ui:&mut egui::Ui,icon:icons::Icon,active:bool,tip:&str,sense:egui::Sense)->egui::Response{
    let response = ui.add_sized(
        [17., ROW_HEIGHT],
        egui::Button::new("").frame_when_inactive(false).sense(sense),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), active, tip)
    });
    icons::paint(
        ui,
        response.rect,
        icon,
        if !ui.is_enabled() || !active {
            Color32::from_rgb(113, 124, 141)
        } else {
            Color32::from_rgb(191, 217, 239)
        },
    );
    response.on_hover_text(tip)
}

fn header_icon(ui: &mut egui::Ui, icon: icons::Icon, tip: &str) {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(17., ROW_HEIGHT), egui::Sense::hover());
    icons::paint(ui, rect, icon, Color32::from_rgb(164, 178, 197));
    response.on_hover_text(tip);
}

pub(super) fn source_icon(doc: &Document, layer: &Layer) -> icons::Icon {
    use icons::Icon;
    if layer.camera.is_some() {
        return Icon::Camera;
    }
    if let Some(light)=&layer.light {
        use aetherflow_headless::scene_lights::Kind;
        return match light.kind {
            Kind::Directional=>Icon::DirectionalLight,
            Kind::Point=>Icon::PointLight,
            Kind::Spot=>Icon::SpotLight,
            Kind::Area=>Icon::AreaLight,
            Kind::Ambient=>Icon::AmbientLight,
        };
    }
    let source = layer.source.as_deref();
    if let Some(id) = source {
        if aetherflow_headless::text::source(doc, id).is_some() {
            return Icon::Text;
        }
        if doc.compositions.iter().any(|c| c.id == id) {
            return Icon::Composition;
        }
    }
    let kind = source
        .and_then(|id| doc.assets.iter().find(|asset| asset.id == id))
        .map_or(layer.kind.as_str(), |asset| asset.kind.as_str());
    match kind {
        "video" => Icon::Video,
        "audio" => Icon::Audio,
        "image" => Icon::Image,
        "vector" => Icon::Vector,
        "text" => Icon::Text,
        "shape" | "path" => Icon::Ellipse,
        "mesh" => Icon::Cube,
        "null" | "adjustment" => Icon::Null,
        _ => Icon::Solid,
    }
}

impl Studio {
    pub(super) fn timeline_column_headers(&mut self, ui: &mut egui::Ui, columns: Columns) {
        let min = ui.cursor().min;
        let background = Rect::from_min_size(min, egui::vec2(ui.available_width(), ROW_HEIGHT));
        ui.painter()
            .rect_filled(background, 0., Color32::from_rgb(40, 46, 57));
        ui.spacing_mut().item_spacing.x = 0.;
        cell(ui, columns.av, |ui| {
            for (icon, tip) in [
                (icons::Icon::Eye, "Visibility"),
                (icons::Icon::Solo, "Solo"),
            ] {
                header_icon(ui, icon, tip);
            }
        });
        cell(ui, columns.layer, |ui| {
            header_band(ui, ui.max_rect(), "Layer Name")
        });
        cell(ui, columns.switches, |ui| {
            header_icon(ui, icons::Icon::MotionBlur, "Motion Blur");
            header_icon(ui, icons::Icon::Cube, "3D Layer");
        });
        for (index, width, title) in [
            (3, columns.mode, "Mode"),
            (4, columns.matte, "Track Matte"),
            (2, columns.parent, "Parent & Link"),
        ] {
            if width < 24. {
                if width > 0. {
                    cell(ui, width, |_| {});
                }
                continue;
            }
            let edge = ui.cursor().left() + width;
            cell(ui, width, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(title).small()).truncate())
                    .on_hover_text(title);
            });
            let grip = Rect::from_min_max(
                egui::pos2(edge - 3., min.y),
                egui::pos2(edge + 3., min.y + ROW_HEIGHT),
            );
            let resize = ui
                .interact(
                    grip.intersect(ui.clip_rect()),
                    ui.id().with(("resize-column", index)),
                    egui::Sense::drag(),
                )
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            if resize.dragged() {
                self.ux.prefs.timeline_columns[index] = (self.ux.prefs.timeline_columns[index]
                    + ui.input(|i| i.pointer.delta().x))
                .clamp(24., 1200.);
            }
        }
        ui.painter().hline(
            background.x_range(),
            background.bottom(),
            egui::Stroke::new(1., Color32::from_rgb(62, 70, 84)),
        );
    }
    pub(super) fn toggle_layer_motion_blur(&mut self, id: &str) {
        let mut doc = self.session.snapshot().document;
        let c = doc.composition_mut();
        let Some(layer) = c.layers.iter_mut().find(|l| l.id == id) else {
            return;
        };
        layer.motion_blur = !layer.motion_blur;
        // Arming a layer makes the feature visible immediately; the master remains
        // available as an explicit preview override thereafter.
        if layer.motion_blur {
            c.motion_blur.enabled = true;
        }
        editor::feature(&mut doc, "motion-blur.v1");
        self.replace_project(doc);
    }
    pub(super) fn timeline_toggle_cells(&mut self, ui: &mut egui::Ui, layer: &Layer, width: f32) {
        cell(ui,width,|ui|{
            let comp=self.session.document().composition().id.clone();
            for (column,icon,allowed,state,tip) in [
                (PaintColumn::MotionBlur,icons::Icon::MotionBlur,true,layer.motion_blur,"Motion Blur"),
                (PaintColumn::ThreeD,icons::Icon::Cube,three_d_allowed(self.session.document(),layer),layer.scene_3d,"Toggle 3D · text becomes live extruded text"),
            ]{
                let shown=self.timeline_paint_preview(&layer.id,column,&PaintTarget::Layer,state,&comp);
                let response=ui.add_enabled_ui(allowed,|ui|switch_with_sense(ui,icon,shown,tip,egui::Sense::click_and_drag())).inner;
                register_row(ui,&response,&layer.id,column,PaintTarget::Layer,state,shown);
            }
        });
    }
    pub(super) fn timeline_mode_cells(
        &mut self,
        ui: &mut egui::Ui,
        layer: &Layer,
        columns: Columns,
    ) {
        use aetherflow_headless::document::{TrackMatte, BLEND_MODES, MATTE_MODES};
        let doc = self.session.snapshot().document;
        let parent = parenting::link(&doc, &layer.id).and_then(|l| l.parent);
        let mut next_parent = parent.clone();
        if next_parent != parent {
            match parenting::assign(&doc, &layer.id, next_parent.as_deref(), self.time()) {
                Ok(d) => self.replace_project(d),
                Err(e) => self.status = e.to_string(),
            }
        }
        let mut blend = layer.blend.clone();
        cell(ui, columns.mode, |ui| {
            if columns.mode < 24. {
                return;
            }
            egui::ComboBox::from_id_salt(("mode-cell", &layer.id))
                .width((columns.mode - 8.).max(16.))
                .truncate()
                .selected_text(&blend)
                .show_ui(ui, |ui| {
                    for m in BLEND_MODES {
                        if (layer.scene_3d || layer.kind == "adjustment") && aetherflow_headless::document::expanded_blend_mode(m) { continue; }
                        ui.selectable_value(&mut blend, m.into(), m);
                    }
                });
        });
        let mut source = layer.matte.as_ref().map(|m| m.layer.clone());
        let mut mode = layer
            .matte
            .as_ref()
            .map_or("alpha".into(), |m| m.mode.clone());
        cell(ui, columns.matte, |ui| {
            if columns.matte < 24. {
                return;
            }
            egui::ComboBox::from_id_salt(("matte-cell", &layer.id))
                .width(if source.is_some() && columns.matte >= 68. {
                    (columns.matte * 0.55 - 10.).max(12.)
                } else {
                    (columns.matte - 8.).max(12.)
                })
                .truncate()
                .selected_text(
                    source
                        .as_ref()
                        .and_then(|id| doc.composition().layers.iter().find(|l| &l.id == id))
                        .map_or("None", |l| l.name.as_str()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut source, None, "None");
                    for l in &doc.composition().layers {
                        if l.id != layer.id {
                            ui.selectable_value(&mut source, Some(l.id.clone()), &l.name);
                        }
                    }
                });
            if source.is_some() && columns.matte >= 68. {
                egui::ComboBox::from_id_salt(("matte-type-cell", &layer.id))
                    .width((columns.matte * 0.45 - 6.).max(16.))
                    .truncate()
                    .selected_text(&mode)
                    .show_ui(ui, |ui| {
                        for m in MATTE_MODES {
                            ui.selectable_value(&mut mode, m.into(), m);
                        }
                    });
            }
        });
        cell(ui, columns.parent, |ui| {
            if columns.parent < 24. {
                return;
            }
            ui.add_enabled_ui(!layer.scene_3d, |ui| {
                egui::ComboBox::from_id_salt(("parent-cell", &layer.id))
                    .width((columns.parent - 8.).max(16.))
                    .truncate()
                    .selected_text(
                        parent
                            .as_ref()
                            .and_then(|id| doc.composition().layers.iter().find(|l| &l.id == id))
                            .map_or("None", |l| l.name.as_str()),
                    )
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut next_parent, None, "None");
                        for l in &doc.composition().layers {
                            if l.id != layer.id && !l.scene_3d {
                                ui.selectable_value(&mut next_parent, Some(l.id.clone()), &l.name);
                            }
                        }
                    })
            });
        });
        let matte = source.map(|layer| TrackMatte { layer, mode });
        if blend != layer.blend || matte != layer.matte {
            let mut next = self.session.snapshot().document;
            if let Some(m) = &matte {
                if layer.matte.as_ref().is_none_or(|old| old.layer != m.layer) {
                    if let Some(source) = next
                        .composition_mut()
                        .layers
                        .iter_mut()
                        .find(|l| l.id == m.layer)
                    {
                        source.visible = false;
                    }
                }
            }
            let target = next
                .composition_mut()
                .layers
                .iter_mut()
                .find(|l| l.id == layer.id)
                .unwrap();
            let expanded = aetherflow_headless::document::expanded_blend_mode(&blend);
            target.blend = blend;
            target.matte = matte;
            editor::feature(&mut next, "blend-mattes.v1");
            if expanded { editor::feature(&mut next, aetherflow_headless::document::EXPANDED_BLEND_FEATURE); }
            self.replace_project(next);
        }
    }
}

#[cfg(test)]
#[test]
fn columns_keep_room_for_layer_names_and_fit_the_timeline_divider() {
    for width in [340., 640., 900.] {
        let compact = Columns::fitting(width, defaults(), 60., false);
        let expanded = Columns::fitting(width, defaults(), 60., true);
        assert!(expanded.layer >= 120.);
        assert_eq!(compact.mode + compact.matte + compact.parent, 0.);
        assert!(expanded.mode > 0. && expanded.matte > 0. && expanded.parent > 0.);
        for row in [compact, expanded] {
            assert_eq!(
                row.av + row.layer + row.switches + row.mode + row.matte + row.parent,
                width.max(44.+60.+156.+if row.mode>0.{334.}else{0.})
            );
        }
    }
}

#[cfg(test)]
mod camera_icon_tests {
    use super::*;

    #[test]
    fn timeline_camera_has_its_own_source_icon() {
        let (doc, id) = aetherflow_headless::scene3d::create_camera(&editor::demo()).unwrap();
        let camera = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == id)
            .unwrap();
        assert!(matches!(source_icon(&doc, camera), icons::Icon::Camera));
    }
}

#[cfg(test)]
#[test]
fn native_expanded_blend_menu_selects_undoes_and_roundtrips() {
    let (tx, _) = mpsc::sync_channel(1);
    let (_, rx) = mpsc::sync_channel(1);
    let mut studio=Studio::from_parts(tx,rx,std::env::temp_dir());
    studio.sync_fields();
    let layer=studio.session.document().composition().layers[0].clone();
    assert_eq!(layer.blend,"normal");
    let before=studio.session.snapshot().document;
    let ctx=egui::Context::default();
    let columns=Columns { av:44., layer:120., switches:60.,mode:170.,matte:0.,parent:0. };
    let render=|s:&mut Studio,events| {
        let mut output=ctx.run_ui(egui::RawInput {
            screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(640.,600.))),
            events,..Default::default()
        }, |root| {
            egui::CentralPanel::default().show(root, |ui| {
                let layer=s.session.document().composition().layers[0].clone();
                ui.horizontal(|ui| s.timeline_mode_cells(ui,&layer,columns));
            });
        });
        output.textures_delta.clear();
        output
    };
    let center=|o:&egui::FullOutput,label:&str| {
        o.shapes.iter().find_map(|s|match &s.shape {
            egui::Shape::Text(t) if t.galley.text()==label => {
                let c=t.pos+t.galley.size()*0.5;
                s.clip_rect.contains(c).then_some(c)
            }
            _=>None
        }).unwrap_or_else(||panic!("missing mode label {label}"))
    };
    let click=|s:&mut Studio,pos| {
        for pressed in [true,false] {
            render(s,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton {
                pos,pressed,button:egui::PointerButton::Primary,modifiers:egui::Modifiers::NONE
            }]);
        }
        render(s,vec![])
    };
    let first=render(&mut studio,vec![]);
    let menu=click(&mut studio,center(&first,"normal"));
    let _=click(&mut studio,center(&menu,"soft-light"));
    let after=studio.session.snapshot().document;
    assert_eq!(after.composition().layers[0].blend,"soft-light");
    assert!(after.required_features.iter().any(|f|f==aetherflow_headless::document::EXPANDED_BLEND_FEATURE));
    assert_eq!(Document::parse(&after.serialize().unwrap()).unwrap(),after);
    studio.session.undo(studio.session.revision()).unwrap();
    assert_eq!(studio.session.snapshot().document,before);
    studio.session.redo(studio.session.revision()).unwrap();
    assert_eq!(studio.session.snapshot().document,after);
}

/// A single Timeline column gesture. Every target is scoped to the
/// captured document revision/composition/workspace/playhead.
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord)]
pub(super) enum PaintColumn { Visibility, Solo, MotionBlur, ThreeD, Key }
#[derive(Clone,Debug,PartialEq,Eq,PartialOrd,Ord)]
pub(super) enum PaintTarget {
    Layer,
    Property(String),
    Mask{index:usize,leaf:String},
    Effect{index:usize,property:String},
    EffectGroup{index:usize,properties:Vec<String>},
}
#[derive(Clone,Debug,PartialEq,Eq,PartialOrd,Ord)]
struct PaintId { column:PaintColumn, layer:String, target:PaintTarget }
pub(super) struct VisibilityPaint {
    session:u64, revision:u64, composition:String, workspace:u64,
    layer:egui::LayerId, time:Time, column:PaintColumn, first:PaintId, target:bool,
    visited:std::collections::BTreeSet<PaintId>, position:egui::Pos2, press:egui::Pos2, moved:bool,
    scroll:[f32;2], geometry:Vec<(PaintId,Rect)>, last_frame:u64,cancelled:bool,
}
#[derive(Clone,Debug)]
pub(super) struct VisibilityRow {
    pub(super) id:String,pub(super) rect:Rect,pub(super) visible:bool,pub(super) shown:bool,
    pub(super) keyboard_clicked:bool,pub(super) column:PaintColumn,pub(super) target:PaintTarget,
}
impl VisibilityRow{
    fn key(&self)->PaintId{PaintId{column:self.column,layer:self.id.clone(),target:self.target.clone()}}
    fn crosses(&self,a:egui::Pos2,b:egui::Pos2)->bool{
        let mut lo=0.0f32;let mut hi=1.0f32;
        for (start,delta,min,max) in [(a.x,b.x-a.x,self.rect.left(),self.rect.right()),(a.y,b.y-a.y,self.rect.top(),self.rect.bottom())] {
            if delta==0.0 {if start<min||start>max{return false;}}
            else{let p=(min-start)/delta;let q=(max-start)/delta;lo=lo.max(p.min(q));hi=hi.min(p.max(q));if lo>hi{return false;}}
        }
        lo<=hi
    }
}
impl VisibilityPaint {
    fn traverse(&mut self,to:egui::Pos2,rows:&[VisibilityRow]){
        self.moved|=self.press.distance(to)>4.;
        if !self.cancelled {for row in rows.iter().filter(|r|r.column==self.column){if row.crosses(self.position,to){self.visited.insert(row.key());}}}
        self.position=to;
    }
    fn cancel(&mut self){self.cancelled=true;self.visited.clear();}
}
fn rows_key()->egui::Id{egui::Id::new("timeline-column-paint-collector")}
type PaintRows=std::sync::Arc<std::sync::Mutex<Vec<VisibilityRow>>>;
pub(super) fn begin_rows(ctx:&egui::Context){ctx.data_mut(|d|d.insert_temp(rows_key(),PaintRows::default()));}
pub(super) fn end_rows(ctx:&egui::Context)->Vec<VisibilityRow>{
    let rows=ctx.data_mut(|d|d.remove_temp::<PaintRows>(rows_key()));rows.map(|r|std::mem::take(&mut *r.lock().unwrap())).unwrap_or_default()
}
pub(super) fn collecting_rows(ctx:&egui::Context)->bool{ctx.data(|d|d.get_temp::<PaintRows>(rows_key()).is_some())}
/// Register an actual clipped Timeline widget. Returns false outside Timeline
/// (Inspector and other contexts retain their own ordinary click behaviors).
pub(super) fn register_row(ui:&egui::Ui,response:&egui::Response,id:&str,column:PaintColumn,target:PaintTarget,visible:bool,shown:bool)->bool{
    let rect=response.rect.intersect(ui.clip_rect());
    let Some(rows)=ui.ctx().data(|d|d.get_temp::<PaintRows>(rows_key()))else{return false;};
    if ui.is_enabled()&&response.enabled()&&rect.is_positive(){rows.lock().unwrap().push(VisibilityRow{id:id.into(),rect,visible,shown,keyboard_clicked:response.clicked(),column,target});}
    true
}
/// Effect property row owner already comes from the native Timeline
/// effect editor. Revision capture makes legacy index safe during gesture.
pub(super) fn register_effect_row(ui:&egui::Ui,response:&egui::Response,properties:&[&str],here:bool)->bool{
    let owner=ui.ctx().data(|d|d.get_temp::<(String,usize,u64)>(egui::Id::new("effect-reveal-current-owner")));
    let Some((id,index,_))=owner else{return false;};
    let target=if properties.len()==1{PaintTarget::Effect{index,property:properties[0].into()}}
        else{PaintTarget::EffectGroup{index,properties:properties.iter().map(|p|(*p).into()).collect()}};
    register_row(ui,response,&id,PaintColumn::Key,target,here,here)
}
fn layer_state(l:&Layer,column:PaintColumn)->bool{
    match column{PaintColumn::Visibility=>l.visible,PaintColumn::Solo=>l.solo,PaintColumn::MotionBlur=>l.motion_blur,PaintColumn::ThreeD=>l.scene_3d,PaintColumn::Key=>false}
}
fn three_d_allowed(doc:&Document,l:&Layer)->bool{l.kind!="adjustment"&&l.camera.is_none()&&l.light.is_none()&&!workspace::is_audio(doc,l)}
fn solo_allowed(l:&Layer)->bool{l.camera.is_none()&&l.light.is_none()&&l.kind!="null"}
impl Studio {
    pub(super) fn timeline_paint_preview(&self,id:&str,column:PaintColumn,target:&PaintTarget,visible:bool,composition:&str)->bool{
        self.visibility_paint.as_ref().filter(|g|!g.cancelled&&g.composition==composition
            &&g.session==self.session.session_id()&&g.revision==self.session.revision()&&g.workspace==self.workspace_generation
            &&g.time==self.time()&&g.visited.contains(&PaintId{column,layer:id.into(),target:target.clone()})).map_or(visible,|g|g.target)
    }
    pub(super) fn timeline_visibility_preview(&self,id:&str,visible:bool,composition:&str)->bool{
        self.timeline_paint_preview(id,PaintColumn::Visibility,&PaintTarget::Layer,visible,composition)
    }
    pub(super) fn timeline_visibility_input(&mut self,ui:&egui::Ui,ctx:&egui::Context,doc:&Document,
        rows:&[VisibilityRow],events:&mut Vec<egui::Event>){
        #[cfg(test)] ctx.data_mut(|d|{
            d.insert_temp(egui::Id::new("timeline-visible-eye-rows"),rows.iter().filter(|r|r.column==PaintColumn::Visibility).cloned().collect::<Vec<_>>());
            d.insert_temp(egui::Id::new("timeline-visible-paint-rows"),rows.to_vec());
        });
        let frame=ctx.cumulative_frame_nr();
        let (focused,escape,down)=ctx.input(|i|(i.focused,i.key_pressed(egui::Key::Escape),i.pointer.primary_down()));
        let scroll=[self.time_view.outline_scroll,self.time_view.vertical_offset];let id=&doc.composition().id;
        let geometry=||rows.iter().map(|r|(r.key(),r.rect)).collect::<Vec<_>>();
        let blocked=self.dialog_open()||self.timeline_scrub||self.time_view.scrub_drag.is_some()
            ||self.marker_state.busy||self.marker_state.drag.is_some()||self.authoring.work_drag.is_some()
            ||self.key_drag.is_some()||self.layer_drag.is_some()||self.layer_marquee.is_some()||self.clip_drag.is_some()
            ||self.alpha.gesture.is_some()||self.pen.drawing||self.pen.point_drag.is_some()||self.pen.marquee.is_some()||self.pen.drag.is_some();
        let geometry_interrupted=events.iter().any(|e|matches!(e,egui::Event::MouseWheel{..}|egui::Event::PointerGone));
        let mut gesture=self.visibility_paint.take();let mut owned=gesture.is_some();
        if let Some(g)=gesture.as_mut(){
            let scope_changed=g.session!=self.session.session_id()||g.revision!=self.session.revision()||g.composition!=*id
                ||g.time!=self.time()||g.workspace!=self.workspace_generation||g.layer!=ui.layer_id()
                ||frame.saturating_sub(g.last_frame)>1||g.scroll.iter().zip(scroll).any(|(a,b)|(*a-b).abs()>0.01)
                // Disclosure animation may expose more property rows while
                // the pointer is held. Keep the captured column anchored:
                // a stationary row can grow into its clip, but movement
                // of existing row origins or a lost visited target cancels.
                ||g.geometry.iter().filter(|(i,_)|i.column==g.column).any(|(i,r)|{
                    match rows.iter().find(|row|row.key()==*i){
                        Some(row)=> (r.left()-row.rect.left()).abs()>0.1
                            ||(r.right()-row.rect.right()).abs()>0.1
                            ||(r.top()-row.rect.top()).abs()>0.1,
                        None=>g.visited.contains(i),
                    }
                });
            if !focused||escape||blocked||geometry_interrupted||scope_changed{g.cancel();}
            g.last_frame=frame;g.geometry=geometry();
        }
        for event in events.iter(){match event{
            egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed:true,..} if gesture.is_none()=>{
                if focused&&!escape&&!blocked&&!geometry_interrupted&&ctx.layer_id_at(*pos)==Some(ui.layer_id()){
                    if let Some(row)=rows.iter().find(|r|r.rect.contains(*pos)){
                        owned=true;
                        if self.flush_fields()&&self.session.document().composition().id==*id{
                            let target=!row.visible;self.playing=false;
                            let first=row.key();
                            gesture=Some(VisibilityPaint{session:self.session.session_id(),revision:self.session.revision(),composition:id.clone(),workspace:self.workspace_generation,
                                layer:ui.layer_id(),time:self.time(),column:row.column,target,first:first.clone(),visited:std::iter::once(first).collect(),
                                position:*pos,press:*pos,moved:false,scroll,geometry:geometry(),last_frame:frame,cancelled:false});
                            ctx.request_repaint();
                        }
                    }
                }
            }
            egui::Event::PointerMoved(pos)=>if let Some(g)=gesture.as_mut(){g.traverse(*pos,rows);ctx.request_repaint();},
            egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed:false,..}=>if let Some(mut g)=gesture.take(){
                g.traverse(*pos,rows);
                if !g.cancelled&&self.session.session_id()==g.session&&self.session.revision()==g.revision&&self.session.document().composition().id==g.composition&&self.time()==g.time{
                    self.commit_timeline_column(g.column,g.target,g.time,&g.first,&g.visited,g.moved);
                }
                ctx.request_repaint();
            },
            egui::Event::PointerGone=>if let Some(g)=gesture.as_mut(){g.cancel();},
            _=>{}
        }}
        if !down&&gesture.is_some(){gesture=None;owned=true;ctx.request_repaint();}
        if !owned&&focused&&!escape&&!blocked{
            let pointer_event=ctx.input(|i|i.pointer.primary_pressed()||i.pointer.primary_released()||i.pointer.primary_down())
                ||events.iter().any(|e|matches!(e,egui::Event::PointerButton{..}));
            if !pointer_event{if let Some(row)=rows.iter().find(|r|r.keyboard_clicked){
                let first=row.key();self.commit_timeline_column(row.column,!row.visible,self.time(),&first,&std::iter::once(first.clone()).collect(),false);
            }}
        }
        self.visibility_paint=gesture;
        if owned{events.clear();}
    }
    fn commit_timeline_column(&mut self,column:PaintColumn,target:bool,time:Time,first:&PaintId,visited:&std::collections::BTreeSet<PaintId>,moved:bool){
        if column==PaintColumn::ThreeD&&!moved&&visited.len()==1{
            // Preserve the original single-click selected-layer group behavior.
            if !self.selected_ids().contains(&first.layer){self.select_layer(&first.layer);}
            self.set_layers_3d(target);return;
        }
        let before=self.session.snapshot().document;
        let Ok(mut scratch)=Session::new(before.clone()) else{return;};
        let mut skipped=0usize;
        for item in visited{
            let doc=scratch.document().clone();
            let Some(l)=doc.composition().layers.iter().find(|l|l.id==item.layer)else{skipped+=1;continue;};
            let commands: aetherflow_headless::Result<Vec<Command>>=match item.target.clone(){
                PaintTarget::Layer=>if layer_state(l,column)==target{Ok(vec![])}else{match column{
                    PaintColumn::Visibility=>Ok(vec![Command::Visible{layer:item.layer.clone(),value:target}]),
                    PaintColumn::Solo if solo_allowed(l)=>Ok(vec![Command::Solo{layer:item.layer.clone(),value:target}]),
                    PaintColumn::MotionBlur=>{
                        let mut next=doc.clone();let c=next.composition_mut();c.layers.iter_mut().find(|l|l.id==item.layer).unwrap().motion_blur=target;
                        if target{c.motion_blur.enabled=true;}editor::feature(&mut next,"motion-blur.v1");Ok(vec![Command::ReplaceDocument{document:next}])
                    }
                    PaintColumn::ThreeD if three_d_allowed(&doc,l)=>workspace::timeline_toggle_3d_document(&doc,&[item.layer.clone()],target).map(|document|vec![Command::ReplaceDocument{document}]),
                    _=>Err(aetherflow_headless::error("INVALID_PROPERTY",&item.layer,"Unavailable Timeline switch")),
                }},
                PaintTarget::Property(property)=>{
                    let view=aetherflow_headless::modifiers::edit_layer(l);
                    let here=view.tracks.iter().any(|t|t.property==property&&t.keys.iter().any(|k|k.time.compare(time).is_eq()));
                    if here==target{Ok(vec![])}
                    else if property==aetherflow_headless::text_animation::PROPERTY{aetherflow_headless::text_animation::toggle_key(&doc,l,time)}
                    else{editor::toggle_key(l,&property,time)}
                }
                PaintTarget::Mask{index,leaf}=>{
                    let here=l.masks.get(index).and_then(|m|m.id.as_deref()).is_some_and(|id|{
                        let property=aetherflow_headless::mask_animation::property(id,&leaf);
                        l.tracks.iter().any(|track|track.property==property&&track.keys.iter().any(|key|key.time.compare(time).is_eq()))
                    });
                    if here==target{Ok(vec![])}
                    else if l.scene_3d||!self.mask_edit_guard("key"){Err(aetherflow_headless::error("INVALID_PROPERTY",&item.layer,"Unavailable mask key target"))}
                    else{workspace::timeline_mask_key_commands(&doc,&item.layer,index,&leaf,time)}
                }
                PaintTarget::Effect{index,property}=>workspace::timeline_effect_key_commands(&doc,&item.layer,index,&[property],time,target),
                PaintTarget::EffectGroup{index,properties}=>workspace::timeline_effect_key_commands(&doc,&item.layer,index,&properties,time,target),
            };
            match commands{Ok(v) if v.is_empty()=>{},Ok(v)=>if scratch.apply(scratch.revision(),&v).is_err(){skipped+=1;},Err(_)=>skipped+=1,}
        }
        if scratch.document()!=&before{
            if matches!(column,PaintColumn::ThreeD|PaintColumn::MotionBlur){self.replace_project(scratch.document().clone());}
            else{self.apply(vec![Command::ReplaceDocument{document:scratch.document().clone()}]);}
        }
        if skipped>0{self.status=format!("Timeline paint skipped {skipped} unavailable target(s)");}
    }
}
