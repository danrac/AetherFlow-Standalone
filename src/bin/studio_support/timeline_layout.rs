use super::*;
const WORK_AREA: &str = "org.aetherflow.work-areas";
// Header geometry in logical points. Keep the visible arrow entirely in
// its own scrubbing lane, above the independent range handles and ruler
// marks. The time ruler's X mapping is unchanged.
pub(super) const RULER_HEIGHT:f32=15.;
pub(super) const RANGE_HEIGHT:f32=28.;
const SCRUB_LANE_HEIGHT:f32=18.;
const HANDLE_HALF_WIDTH:f32=7.;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum ScrubOwner { Band, Ruler }
#[derive(Clone,Copy,Debug)]
pub(super) struct ScrubDrag {
    pub owner:ScrubOwner,
    offset:f32,
}
fn band_scrub_rect(rect:Rect)->Rect{
    Rect::from_min_max(rect.min,egui::pos2(rect.right(),rect.top()+SCRUB_LANE_HEIGHT))
}
fn playhead_arrow_hit(rect:Rect,x:f32)->Rect{
    Rect::from_min_max(egui::pos2(x-HANDLE_HALF_WIDTH,rect.top()+2.),
        egui::pos2(x+HANDLE_HALF_WIDTH,rect.bottom())).intersect(rect)
}
pub(super) fn frame_at(ruler:Rect,x:f32,start:f64,span:f64,frames:i64)->i64 {
    (start+f64::from((x-ruler.left())/ruler.width().max(1.))*span).round()
        .clamp(0.,(frames.max(1)-1) as f64) as i64
}

/// Ruler, playhead and key glyphs share this coordinate, including frame
/// zero and the first visible frame after scrolling. No decorative inset.
pub(super) fn frame_x(ruler:Rect,frame:f64,start:f64,span:f64)->f32{
    ruler.left()+ruler.width()*((frame-start)/span.max(f64::EPSILON)) as f32
}
/// Keep the full normal 14-point hit target inside the time lane even at
/// either boundary. Only the interaction rect is translated inward; the
/// painted diamond always remains centered on its actual frame coordinate.
pub(super) fn key_hit(lane:Rect,clip:Rect,center:egui::Pos2)->Rect{
    let width=14_f32.min(lane.width().max(0.));
    let half=width*0.5;
    let x=center.x.clamp(lane.left()+half,(lane.right()-half).max(lane.left()+half));
    Rect::from_center_size(egui::pos2(x,center.y),egui::vec2(width,14.))
        .intersect(lane).intersect(clip)
}


/// Timeline range metadata controls transport and export defaults, not rendered pixels.
pub(super) fn same_preview_content(before: &Document, after: &Document) -> bool {
    before.active_composition == after.active_composition
        && before.format == after.format
        && before.schema_version == after.schema_version
        && before.required_features == after.required_features
        && before.document_id == after.document_id
        && before.assets == after.assets
        && before.compositions == after.compositions
        && before
            .extensions
            .iter()
            .filter(|(key, _)| key.as_str() != WORK_AREA)
            .eq(after
                .extensions
                .iter()
                .filter(|(key, _)| key.as_str() != WORK_AREA))
}
pub(super) fn work_area(doc: &Document) -> (i64, i64) {
    let end = editor::timeline_frames(doc).unwrap_or(1).max(1) - 1;
    let value = doc
        .extensions
        .get(WORK_AREA)
        .and_then(|v| v.get(&doc.composition().id));
    let first = value
        .and_then(|v| v.get(0))
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .clamp(0, end);
    let last = value
        .and_then(|v| v.get(1))
        .and_then(|v| v.as_i64())
        .unwrap_or(end)
        .clamp(first, end);
    (first, last)
}
/// Physical left pane and logical content are independent. Optional columns
/// expand the effective split, but do not overwrite the user's saved width.
#[derive(Clone,Copy,Debug)]
pub(super) struct OutlineSplit {
    pub visible:f32,
    pub content:f32,
    pub scroll:f32,
}
impl OutlineSplit {
    pub(super) fn new(available:f32,preferred:f32,base_min:f32,min:f32,scroll:f32)->Self {
        let available=available.max(1.);
        let reserve=(available*0.34).min(150.).max(40.).min(available*0.5);
        let max_visible=(available-reserve-18.).max(1.);
        // A deliberately narrow saved outline stays clipped, rather than snapping
        // to all optional columns. Normal authored widths still auto-expand
        // for enabled modes when the surrounding panel has room.
        let requested=if preferred<base_min {preferred.max(1.)} else {preferred.max(min)};
        let visible=requested.min(max_visible);
        let content=visible.max(min);
        Self{visible,content,scroll:scroll.clamp(0.,(content-visible).max(0.))}
    }
    pub(super) fn overflow(self)->f32{(self.content-self.visible).max(0.)}
    pub(super) fn scope_id()->egui::Id{egui::Id::new("timeline-outline-scope")}
    pub(super) fn current(ui:&egui::Ui)->Option<Self>{
        ui.ctx().data(|d|d.get_temp(Self::scope_id()))
    }
    pub(super) fn body_rect(self,rect:Rect)->Rect {
        Rect::from_min_size(rect.min-egui::vec2(self.scroll,0.),
            egui::vec2(rect.width()+self.overflow(),rect.height()))
    }
}
impl Studio {
    /// Separates the composition tab strip from the timeline controls below it.
    /// This is intentionally a visual-only boundary; the layer/time divider
    /// remains the draggable vertical control inside the timeline body.
    pub(super) fn timeline_header_divider(&mut self, ui: &mut egui::Ui) {
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(1.), 1.),
            egui::Sense::hover(),
        );
        ui.painter().line_segment(
            [rect.left_center(), rect.right_center()],
            egui::Stroke::new(1., Color32::from_rgb(67, 74, 86)),
        );
        ui.add_space(3.);
    }

    pub(super) fn timeline_divider(&mut self, ui: &mut egui::Ui) -> OutlineSplit {
        let minimum=timeline_columns::Columns::min_width(self.ux.prefs.timeline_toggle_width,self.ux.show_modes);
        let base_minimum=timeline_columns::Columns::min_width(self.ux.prefs.timeline_toggle_width,false);
        let split=|preferred,scroll| OutlineSplit::new(ui.available_width(),preferred,base_minimum,minimum,scroll);
        let current=split(self.ux.prefs.timeline_width,self.time_view.outline_scroll);
        let x=ui.cursor().left()+current.visible+ui.spacing().item_spacing.x*0.5;
        let rect=Rect::from_min_max(egui::pos2(x-3.,ui.cursor().top()),egui::pos2(x+3.,ui.max_rect().bottom()));
        let response=ui.interact(rect,ui.id().with("layer-time-divider"),egui::Sense::drag())
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        ui.painter().line_segment([rect.center_top(),rect.center_bottom()],egui::Stroke::new(1.,Color32::from_gray(86)));
        if response.dragged(){
            // Pointer delta, not cumulative drag_delta, avoids accumulating
            // the entire drag every repaint. One preference, no document edit.
            self.ux.prefs.timeline_width=(current.visible+ui.input(|i|i.pointer.delta().x)).max(minimum);
        }
        let mut result=split(self.ux.prefs.timeline_width,self.time_view.outline_scroll);
        if result.overflow()>0. {
            // Horizontal trackpad over the outline scrolls only the outline.
            let left=ui.cursor().left();let right=left+result.visible;
            let delta=ui.input(|i|if i.pointer.hover_pos().is_some_and(|p|p.x>=left&&p.x<right&&ui.max_rect().contains(p))&&!i.modifiers.shift {i.smooth_scroll_delta.x}else{0.});
            if delta!=0.{
                result.scroll=(result.scroll-delta).clamp(0.,result.overflow());
                ui.input_mut(|i|i.smooth_scroll_delta.x=0.);
            }
        }
        self.time_view.outline_scroll=result.scroll;
        result
    }
    pub(super) fn timeline_outline_scroll(&mut self,ui:&mut egui::Ui,split:OutlineSplit)->OutlineSplit {
        if split.overflow()<=0.{return split;}
        let mut next=split;
        ui.horizontal(|ui|{
            let width=(split.visible-8.).max(1.);
            ui.spacing_mut().slider_width=width;
            ui.add_sized([width,16.],egui::Slider::new(&mut next.scroll,0.0..=split.overflow()).show_value(false))
                .on_hover_text("Scroll layer/property columns horizontally");
        });
        self.time_view.outline_scroll=next.scroll;
        next
    }
    pub(super) fn set_work_area(&mut self, doc: &Document, first: i64, last: i64) {
        self.playing = false;
        let mut document = doc.clone();
        let id = document.composition().id.clone();
        let map = document
            .extensions
            .entry(WORK_AREA.into())
            .or_insert_with(|| serde_json::json!({}));
        if !map.is_object() {
            *map = serde_json::json!({});
        }
        map[id] = serde_json::json!([first, last]);
        self.apply(vec![Command::ReplaceDocument { document }]);
    }
    /// Header scrubbing has a single persistent pointer owner. Press is
    /// claimed by the actual egui response; once held, capture follows the
    /// primary pointer even if it crosses a marker, row, scrollbar, or the
    /// dock edge. No need to wait for egui's drag-distance threshold.
    pub(super) fn timeline_header_scrub(&mut self,ui:&egui::Ui,doc:&Document,
        response:&egui::Response,owner:ScrubOwner,hit:Rect,arrow:Option<Rect>,
        blocked:bool)->bool {
        let input=ui.input(|i| (i.focused,i.key_pressed(egui::Key::Escape),
            i.pointer.primary_pressed(),i.pointer.primary_down(),i.pointer.primary_released(),
            i.pointer.press_origin(),i.pointer.latest_pos(),i.modifiers));
        let (focused,escape,pressed,down,released,origin,pointer,modifiers)=input;
        let active=self.time_view.scrub_drag.filter(|d|d.owner==owner);
        if !focused||escape||self.dialog_open()||active.is_some()&&!self.timeline_scrub {
            if active.is_some(){self.time_view.scrub_drag=None;self.timeline_scrub=false;}
            return active.is_some();
        }
        let (start,span)=self.timeline_view(doc);
        let frames=editor::timeline_frames(doc).unwrap_or(1);
        let rect=response.rect;
        if let Some(drag)=active {
            let next=pointer.map(|p|frame_at(rect,p.x-drag.offset,start,span,frames));
            let changed=next.is_some_and(|next|next!=self.frame);
            if let Some(next)=next { self.frame=next; }
            if changed||released||!down {
                self.last_timeline_scrub=Some(Instant::now());
                ui.ctx().request_repaint();
            }
            if released||!down {self.time_view.scrub_drag=None;self.timeline_scrub=false;}
            return true;
        }
        let press=origin.filter(|p|pressed&&hit.contains(*p)&&ui.clip_rect().contains(*p));
        if blocked||self.time_view.scrub_drag.is_some()||self.key_drag.is_some()
            ||self.clip_drag.is_some()||self.layer_drag.is_some()||self.authoring.work_drag.is_some()
            ||!response.is_pointer_button_down_on()&&!response.clicked()||press.is_none()
            ||!self.flush_fields(){return false;}
        let p=press.unwrap();
        let offset=if arrow.is_some_and(|r|r.contains(p)){
            p.x-frame_x(rect,self.frame as f64,start,span)
        }else{0.};
        if owner==ScrubOwner::Ruler&&!modifiers.shift&&!modifiers.command&&!modifiers.ctrl {
            self.authoring.selected_keys.clear();
        }
        self.playing=false;
        self.frame=frame_at(rect,p.x-offset,start,span,frames);
        self.reveal_composition_for_timeline_input();
        self.last_timeline_scrub=Some(Instant::now());
        if down&&!released {
            self.time_view.scrub_drag=Some(ScrubDrag{owner,offset});
            self.timeline_scrub=true;
        }
        ui.ctx().request_repaint();
        true
    }
    pub(super) fn timeline_range_strip(&mut self, ui: &mut egui::Ui, doc: &Document, offset: f32) -> bool {
        let frames = editor::timeline_frames(doc).unwrap_or(1).max(1);
        let (view_start, view_span) = self.timeline_view(doc);
        let (mut first, mut last) = work_area(doc);
        if ui.input(|i| i.key_pressed(egui::Key::Escape) || !i.focused) {
            self.authoring.work_drag = None;
        }
        if let Some((a, b, _)) = self.authoring.work_drag {
            first = a;
            last = b;
        }
        ui.horizontal(|ui| {
            ui.allocate_exact_size(egui::vec2(offset,RANGE_HEIGHT),egui::Sense::hover());
            let (rect,response) = ui.allocate_exact_size(egui::vec2((ui.available_width()-if OutlineSplit::current(ui).is_some(){16.}else if self.authoring.graph {45.} else {6.}).max(1.),RANGE_HEIGHT),egui::Sense::click_and_drag());
            let painter=ui.painter().with_clip_rect(rect);
            let range_frame_at = |pointer_x:f32| (view_start+f64::from((pointer_x-rect.left())/rect.width().max(1.))*view_span).round() as i64;
            let x = |f:i64| frame_x(rect,f as f64,view_start,view_span);
            painter.rect_filled(rect,0.,Color32::from_rgb(18,21,27));
            let visible_first = view_start.floor() as i64 - 1;
            let visible_last = (view_start + view_span).ceil() as i64 + 1;
            for (first_cached, last_cached) in preview::cached_ranges(
                self.preview_cache.cached_frames(),
                visible_first,
                visible_last,
            ) {
                let left = x(first_cached);
                painter.rect_filled(
                    Rect::from_min_max(
                        egui::pos2(left, rect.top()),
                        egui::pos2(x(last_cached + 1).max(left + 1.), rect.top() + 3.),
                    ),
                    0.,
                    Color32::from_rgb(87, 190, 136),
                );
            }
            let scrub_lane=band_scrub_rect(rect);
            painter.rect_filled(Rect::from_min_max(egui::pos2(rect.left(),rect.top()+3.),
                scrub_lane.max),1.,Color32::from_rgb(65,69,80));
            let band=Rect::from_min_max(egui::pos2(x(first),scrub_lane.bottom()),egui::pos2(x(last+1),rect.bottom()));
            painter.rect_filled(band,2.,Color32::from_rgb(70,76,95));
            for (edge, position) in [(0, band.left()), (1, band.right())] {
                let painted = Rect::from_center_size(egui::pos2(position, band.center().y), egui::vec2(5., band.height()));
                painter.rect_filled(painted, 1., Color32::from_rgb(162,173,201));
                // egui owns response.id.with(0_usize) for the first tooltip.
                let handle = ui.interact(painted.expand2(egui::vec2(3., 0.)).intersect(rect),
                    response.id.with(("work-area-handle",edge)), egui::Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                if handle.drag_started() && !self.dialog_open() && self.time_view.scrub_drag.is_none() {
                    self.authoring.work_drag = Some((first,last,edge));
                }
                if let Some((a,b,active)) = self.authoring.work_drag.filter(|(_,_,active)| *active == edge) {
                    if let Some(p) = ui.input(|input| input.pointer.latest_pos()) {
                        let frame = range_frame_at(p.x);
                        self.authoring.work_drag = Some(if active == 0 {(frame.clamp(0,b),b,active)}
                            else {(a,(frame-1).clamp(a,frames-1),active)});
                    }
                    if handle.drag_stopped() {
                        let (a,b,_) = self.authoring.work_drag.take().unwrap();
                        self.set_work_area(doc,a,b);
                    }
                }
            }
            // Only the lower work-area end handles suppress scrubbing.
            // The painted arrow cannot overlap either handle or marker.
            let trim_press=ui.input(|i|i.pointer.press_origin().is_some_and(|p|
                [band.left(),band.right()].iter().any(|edge|(*edge-p.x).abs()<=5.5&&p.y>=band.top())));
            let claimed=self.timeline_header_scrub(ui,doc,&response,ScrubOwner::Band,
                rect,Some(playhead_arrow_hit(scrub_lane,x(self.frame))),trim_press);
            let playhead=x(self.frame);
            painter.vline(playhead,rect.y_range(),egui::Stroke::new(1.5,Color32::from_rgb(245,180,113)));
            if playhead>=rect.left()&&playhead<=rect.right(){
                let y=scrub_lane.top()+3.;
                painter.add(egui::Shape::convex_polygon(vec![
                    egui::pos2(playhead-6.,y),egui::pos2(playhead+6.,y),
                    egui::pos2(playhead+6.,y+5.),egui::pos2(playhead,scrub_lane.bottom()-1.),
                    egui::pos2(playhead-6.,y+5.)],Color32::from_rgb(245,180,113),egui::Stroke::NONE));
            }
            response.clone().on_hover_text(format!("Work area: {first}–{last} (inclusive) · Drag playhead or gray band to scrub · Lower handles trim · Right-click for range commands\nGreen: cached frames; dark: not cached"));
            response.context_menu(|ui| {
                if ui.button("Set work area in at playhead").clicked() { self.set_work_area(doc,self.frame.min(last),last); ui.close(); }
                if ui.button("Set work area out at playhead").clicked() { self.set_work_area(doc,first,self.frame.max(first)); ui.close(); }
                if ui.button("Use full composition").clicked() { self.set_work_area(doc,0,frames-1); ui.close(); }
            });
            claimed
        }).inner
    }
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
    fn timeline_test_frame(studio:&mut Studio,ctx:&egui::Context,docked:bool,
        events:Vec<egui::Event>)->(Rect,Rect,Vec<egui::Pos2>) {
        let mut output=ctx.run_ui(egui::RawInput{
            screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(1200.,850.))),
            events,..Default::default()
        },|ui|{
            let doc=studio.session.snapshot().document;
            // Real production dock primitive vs central/maximized panel.
            if docked {
                egui::Panel::bottom("timeline-scrub-test-docked").exact_size(280.)
                    .show(ui,|ui|studio.timeline_panel(ui,ctx,&doc));
            } else {
                egui::CentralPanel::default().show(ui,|ui|studio.timeline_panel(ui,ctx,&doc));
            }
        });
        let range=output.shapes.iter().find_map(|clipped| match &clipped.shape{
            egui::Shape::Rect(r) if r.fill==Color32::from_rgb(18,21,27)
                &&(r.rect.height()-RANGE_HEIGHT).abs()<0.1=>Some(r.rect),
            _=>None,
        }).expect("actual work-area and scrub strip");
        let arrow=output.shapes.iter().find_map(|clipped|match &clipped.shape{
            egui::Shape::Path(p) if p.fill==Color32::from_rgb(245,180,113)
                &&p.points.len()==5=>Some(p.points.clone()),
            _=>None,
        }).unwrap_or_default();
        output.textures_delta.clear();
        (range,studio.ux.timeline_ruler.unwrap(),arrow)
    }
    fn primary(pos:egui::Pos2,pressed:bool)->egui::Event{
        egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,
            pressed,modifiers:egui::Modifiers::NONE}
    }
    fn visibility_fixture(count:usize,states:&[bool])->Studio{
        let mut s=studio();
        let mut d=editor::blank();
        let base=d.composition().layers[0].clone();
        let c=d.composition_mut();c.layers.clear();c.layer_order.clear();
        for i in 0..count {
            let mut l=base.clone();l.id=format!("eye-row-{i}");l.name=format!("Eye row {i}");
            l.visible=states.get(i).copied().unwrap_or(false);
            l.solo=false;l.tracks.clear();l.effects.clear();l.masks.clear();l.modifiers.clear();
            c.layers.push(l.clone());c.layer_order.insert(0,l.id);
        }
        d.validate().unwrap();
        s.session=Session::new(d).unwrap();s.expanded_layers.clear();
        s.selected="eye-row-0".into();s.ux.selected.clear();s.sync_fields();s
    }
    fn eye_rows(ctx:&egui::Context)->Vec<timeline_columns::VisibilityRow>{
        let mut rows=ctx.data(|d|d.get_temp::<Vec<timeline_columns::VisibilityRow>>(egui::Id::new("timeline-visible-eye-rows"))).unwrap();
        rows.sort_by(|a,b|a.rect.center().y.total_cmp(&b.rect.center().y));rows
    }
    fn eye_state(s:&Studio)->Vec<bool>{s.session.document().composition().layers.iter().map(|l|l.visible).collect()}
    fn paint_rows(ctx:&egui::Context,column:timeline_columns::PaintColumn)->Vec<timeline_columns::VisibilityRow>{
        let mut rows=ctx.data(|d|d.get_temp::<Vec<timeline_columns::VisibilityRow>>(egui::Id::new("timeline-visible-paint-rows"))).unwrap();
        rows.retain(|r|r.column==column);rows.sort_by(|a,b|a.rect.center().y.total_cmp(&b.rect.center().y));rows
    }
    #[test]
    fn timeline_solo_motionblur_and_3d_columns_paint_same_state_once(){
        use timeline_columns::PaintColumn;
        for column in [PaintColumn::Solo,PaintColumn::MotionBlur,PaintColumn::ThreeD]{
            for docked in [true,false]{
                let mut s=visibility_fixture(6,&[true,false,true,true,false,true]);
                let mut doc=s.session.snapshot().document;
                if column==PaintColumn::ThreeD{
                    doc=workspace::timeline_toggle_3d_document(&doc,&["eye-row-1".into(),"eye-row-3".into()],true).unwrap();
                }else{
                    for id in ["eye-row-1","eye-row-3"]{
                        let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
                        if column==PaintColumn::Solo{l.solo=true}else{l.motion_blur=true;}
                    }
                    editor::feature(&mut doc,if column==PaintColumn::Solo{"layer-solo.v1"}else{"motion-blur.v1"});
                }
                s.session=Session::new(doc.clone()).unwrap();s.sync_fields();
                let ctx=egui::Context::default();timeline_test_frame(&mut s,&ctx,docked,vec![]);timeline_test_frame(&mut s,&ctx,docked,vec![]);
                let rows=paint_rows(&ctx,column);assert!(rows.len()>=5);
                let a=rows[0].rect.center();let b=rows[4].rect.center();
                let rev=s.session.revision();let history=s.session.history().current;
                timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(a),primary(a,true)]);
                timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(b)]);
                timeline_test_frame(&mut s,&ctx,docked,vec![]);
                assert_eq!(s.session.revision(),rev);assert!(paint_rows(&ctx,column).iter().take(5).all(|r|r.shown));
                timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(a),egui::Event::PointerMoved(b)]);
                let outside=b+egui::vec2(100.,0.);
                timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(outside),primary(outside,false)]);
                let after=s.session.snapshot().document;
                for r in rows.iter().take(5){
                    let l=after.composition().layers.iter().find(|l|l.id==r.id).unwrap();
                    assert!(match column{PaintColumn::Solo=>l.solo,PaintColumn::MotionBlur=>l.motion_blur,PaintColumn::ThreeD=>l.scene_3d,_=>false});
                }
                assert_eq!(s.session.revision(),rev+1);assert_eq!(s.session.history().current,history+1);
                for l in &after.composition().layers{
                    let old=doc.composition().layers.iter().find(|x|x.id==l.id).unwrap();
                    assert_eq!(l.visible,old.visible);
                    if column!=PaintColumn::Solo{assert_eq!(l.solo,old.solo);}
                    if column!=PaintColumn::MotionBlur{assert_eq!(l.motion_blur,old.motion_blur);}
                    if column!=PaintColumn::ThreeD{assert_eq!(l.scene_3d,old.scene_3d);}
                }
                s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&doc);
                s.session.redo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&after);
                assert_eq!(storage::parse_project(&after.serialize().unwrap()).unwrap(),after);
            }
        }
    }
    #[test]
    fn timeline_xyz_diamond_drag_adds_missing_preserves_weighted_existing_and_removes_one_time(){
        use aetherflow_headless::document::{Key,Track,TemporalTangents};
        use timeline_columns::{PaintColumn,PaintTarget};
        let mut s=visibility_fixture(1,&[true]);let id="eye-row-0".to_string();
        let mut doc=workspace::timeline_toggle_3d_document(s.session.document(),&[id.clone()],true).unwrap();
        let time=Time::new(1,2).unwrap();let l=doc.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap();
        let y=Track{property:"objectPositionY".into(),interpolation:"weighted".into(),keys:vec![
            Key{time:Time::new(0,1).unwrap(),value:serde_json::json!(30.),tangents:Some(TemporalTangents{incoming:[0.2,0.3],outgoing:[0.4,0.5],..Default::default()})},
            Key{time,value:serde_json::json!(55.),tangents:Some(TemporalTangents::default())},
            Key{time:Time::new(1,1).unwrap(),value:serde_json::json!(80.),tangents:Some(TemporalTangents::default())}]};
        l.tracks.push(y.clone());editor::feature(&mut doc,"weighted-tangents.v1");editor::feature(&mut doc,"eased-tracks.v1");
        s.session=Session::new(doc.clone()).unwrap();s.selected=id.clone();s.expanded_layers.insert(id.clone());s.ux.property_filter="position".into();
        s.frame=12;s.sync_fields();
        let ctx=egui::Context::default();timeline_test_frame(&mut s,&ctx,false,vec![]);timeline_test_frame(&mut s,&ctx,false,vec![]);
        let rows=paint_rows(&ctx,PaintColumn::Key);assert_eq!(rows.len(),3);
        let names=rows.iter().map(|r|match &r.target{PaintTarget::Property(p)=>p.as_str(),_=>""}).collect::<Vec<_>>();
        assert_eq!(names,["objectPositionX","objectPositionY","objectPositionZ"]);
        let a=rows[0].rect.center();let b=rows[2].rect.center();
        let rev=s.session.revision();
        timeline_test_frame(&mut s,&ctx,false,vec![egui::Event::PointerMoved(a),primary(a,true),egui::Event::PointerMoved(b)]);
        assert_eq!(s.session.revision(),rev);
        timeline_test_frame(&mut s,&ctx,false,vec![]);assert!(paint_rows(&ctx,PaintColumn::Key).iter().all(|r|r.shown));
        timeline_test_frame(&mut s,&ctx,false,vec![primary(b,false)]);
        let after=s.session.snapshot().document;let l=after.composition().layers.iter().find(|l|l.id==id).unwrap();
        assert_eq!(l.tracks.iter().find(|t|t.property=="objectPositionY"),Some(&y));
        for name in names{
            let track=l.tracks.iter().find(|t|t.property==name).unwrap();assert!(track.keys.iter().any(|k|k.time==time));
        }
        assert_eq!(s.session.revision(),rev+1);assert_eq!(s.frame,12);
        timeline_test_frame(&mut s,&ctx,false,vec![]);
        let rows=paint_rows(&ctx,PaintColumn::Key);let a=rows[2].rect.center();let b=rows[0].rect.center();
        timeline_test_frame(&mut s,&ctx,false,vec![egui::Event::PointerMoved(a),primary(a,true),egui::Event::PointerMoved(b),primary(b,false)]);
        let removed=s.session.snapshot().document;let l=removed.composition().layers.iter().find(|l|l.id==id).unwrap();
        let mut expected=y.clone();expected.keys.retain(|k|k.time!=time);
        assert_eq!(l.tracks.iter().find(|t|t.property=="objectPositionY"),Some(&expected));
        assert!(!l.tracks.iter().any(|t|t.property=="objectPositionX"||t.property=="objectPositionZ"));
        assert_eq!(s.session.revision(),rev+2);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&after);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&doc);
    }
    #[test]
    fn live_volume_timeline_eye_is_editable_but_carrier_transform_uses_density_graph(){
        use aetherflow_headless::{volume_graph as vg,workflows as wf};
        let mut d=editor::blank();
        let mut w=wf::new_workflow("live-volume-eye-probe","Live volume eye");
        let field=wf::new_node(&w,vg::FIELD);let fid=field.id.clone();w.nodes.push(field);
        let mut render=wf::new_node(&w,vg::RENDER);let output=render.id.clone();
        render.inputs=vec![Some(wf::Link{node:fid.clone(),port:"Volume".into()})];w.nodes.push(render);
        wf::store(&mut d,&wf::Book{version:1,workflows:vec![w]}).unwrap();
        let(d,owner)=vg::create(&d,"live-volume-eye-probe",&output).unwrap();
        let mut s=studio();s.replace_project(d);s.select_layer(&owner.layer);s.sync_fields();
        let baseline=s.session.snapshot();let ctx=egui::Context::default();
        timeline_test_frame(&mut s,&ctx,false,vec![]);timeline_test_frame(&mut s,&ctx,false,vec![]);
        let p=eye_rows(&ctx).iter().find(|r|r.id==owner.layer).unwrap().rect.center();
        timeline_test_frame(&mut s,&ctx,false,vec![egui::Event::PointerMoved(p),primary(p,true)]);
        timeline_test_frame(&mut s,&ctx,false,vec![primary(p,false)]);
        let hidden=s.session.snapshot();assert_eq!(hidden.revision,baseline.revision+1);
        assert!(!hidden.document.composition().layers.iter().find(|l|l.id==owner.layer).unwrap().visible);
        assert_eq!(wf::read(&hidden.document).unwrap(),wf::read(&baseline.document).unwrap());
        assert_eq!(storage::parse_project(&hidden.document.serialize().unwrap()).unwrap(),hidden.document);
        s.session.undo(s.session.revision()).unwrap();assert_eq!(s.session.document(),&baseline.document);
        let rev=s.session.revision();
        // Native carrier transform is still refused atomically.
        let invalid=Command::Property{layer:owner.layer.clone(),property:"position".into(),value:serde_json::json!([100.,100.])};
        assert!(s.session.apply(rev,&[invalid]).is_err());assert_eq!(s.session.revision(),rev);
        s.set_position([100.,100.]);assert_eq!(s.session.revision(),rev);assert!(s.status.contains("Density graph"));
        // The actual Inspector offers graph navigation instead of generic
        // transform/effect controls, without authoring or changing visibility.
        let ctx=egui::Context::default();
        let draw=|s:&mut Studio,events|ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(640.,520.))),events,focused:true,..Default::default()},|ui|{s.transform_controls(ui);});
        let _=draw(&mut s,vec![]);let _=draw(&mut s,vec![]);
        let pos=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("live-volume-owner-open-graph-test"))).unwrap().center();
        let _=draw(&mut s,vec![egui::Event::PointerMoved(pos),primary(pos,true)]);let _=draw(&mut s,vec![primary(pos,false)]);
        assert_eq!(s.authoring.nodes.workflows.active,owner.workflow);assert_eq!(s.authoring.nodes.workflows.selected.as_deref(),Some(fid.as_str()));assert_eq!(s.session.revision(),rev);
    }

    #[test]
    fn timeline_eye_drag_paints_mixed_rows_in_one_undo_docked_and_maximized(){
        for docked in [true,false] {
            let mut s=visibility_fixture(6,&[true,false,true,false,true,true]);let ctx=egui::Context::default();
            timeline_test_frame(&mut s,&ctx,docked,vec![]);
            timeline_test_frame(&mut s,&ctx,docked,vec![]);
            let rows=eye_rows(&ctx);assert!(rows.len()>=5,"actual visible eye widgets: {}",rows.len());
            let a=rows[0].rect.center();let b=rows[4].rect.center();
            let before=eye_state(&s);let rev=s.session.revision();let history=s.session.history().current;let frame=s.frame;
            timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(a),primary(a,true)]);
            assert!(s.visibility_paint.is_some(),"real eye press owns gesture");
            timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(b)]);
            assert_eq!(s.session.revision(),rev,"no per-row document commits");assert_eq!(eye_state(&s),before);
            timeline_test_frame(&mut s,&ctx,docked,vec![]);
            let preview=eye_rows(&ctx);assert!(preview.iter().take(5).all(|row|!row.shown),"stage all traversed eyes live, including skipped events");
            // Re-enter previously visited rows; never toggle back. Release
            // outside the column but in the same window.
            timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(a),egui::Event::PointerMoved(b)]);
            let outside=b+egui::vec2(180.,0.);
            timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(outside),primary(outside,false)]);
            let after=eye_state(&s);
            for row in rows.iter().take(5){let idx=row.id.strip_prefix("eye-row-").unwrap().parse::<usize>().unwrap();assert!(!after[idx]);}
            assert!(after[5],"unvisited lower row stays visible");
            assert_eq!(s.session.revision(),rev+1);assert_eq!(s.session.history().current,history+1);
            assert_eq!(s.frame,frame);assert!(s.session.document().composition().layers.iter().all(|l|!l.solo));
            assert!(s.visibility_paint.is_none());
            s.session.undo(s.session.revision()).unwrap();assert_eq!(eye_state(&s),before);
            s.session.redo(s.session.revision()).unwrap();assert_eq!(eye_state(&s),after);
            let reopened=storage::parse_project(&s.session.document().serialize().unwrap()).unwrap();
            assert_eq!(reopened,s.session.snapshot().document);
        }
    }
    #[test]
    fn timeline_eye_drag_up_show_and_outside_column_does_not_paint_solo_or_skipped_rows(){
        let mut s=visibility_fixture(7,&[false,false,false,false,false,false,false]);let ctx=egui::Context::default();
        timeline_test_frame(&mut s,&ctx,false,vec![]);timeline_test_frame(&mut s,&ctx,false,vec![]);
        let r=eye_rows(&ctx);assert_eq!(r.len(),7);
        let p=|i:usize|r[i].rect.center();
        timeline_test_frame(&mut s,&ctx,false,vec![egui::Event::PointerMoved(p(6)),primary(p(6),true)]);
        timeline_test_frame(&mut s,&ctx,false,vec![egui::Event::PointerMoved(p(4))]);
        let outside4=p(4)+egui::vec2(20.,0.);let outside1=p(1)+egui::vec2(20.,0.);
        timeline_test_frame(&mut s,&ctx,false,vec![egui::Event::PointerMoved(outside4),egui::Event::PointerMoved(outside1),egui::Event::PointerMoved(p(1))]);
        timeline_test_frame(&mut s,&ctx,false,vec![primary(p(1),false)]);
        assert_eq!(eye_state(&s),vec![false,true,false,false,true,true,true]);
        assert!(s.session.document().composition().layers.iter().all(|l|!l.solo));
        assert_eq!(s.session.history().current,1);
        // A normal click still toggles exactly one layer and the adjacent
        // Solo button remains separate.
        let first=eye_rows(&ctx)[0].rect.center();
        timeline_test_frame(&mut s,&ctx,false,vec![egui::Event::PointerMoved(first),primary(first,true)]);
        timeline_test_frame(&mut s,&ctx,false,vec![primary(first,false)]);
        assert!(eye_state(&s)[0]);assert_eq!(s.session.history().current,2);
        let solo=first+egui::vec2(19.,0.);
        timeline_test_frame(&mut s,&ctx,false,vec![egui::Event::PointerMoved(solo),primary(solo,true)]);
        timeline_test_frame(&mut s,&ctx,false,vec![primary(solo,false)]);
        assert!(s.session.document().composition().layers[0].solo);
        assert!(eye_state(&s)[0],"solo doesn't change visibility");
    }
    #[test]
    fn timeline_eye_drag_escape_wheel_and_revision_change_cancel_without_partial_edits(){
        let mut s=visibility_fixture(20,&[true,true,true,true,true,true]);let ctx=egui::Context::default();
        timeline_test_frame(&mut s,&ctx,true,vec![]);timeline_test_frame(&mut s,&ctx,true,vec![]);
        let before=eye_state(&s);let history=s.session.history().current;
        let rows=eye_rows(&ctx);assert!(rows.len()<20&&rows.len()>=3);
        let a=rows[0].rect.center();let b=rows[2].rect.center();
        timeline_test_frame(&mut s,&ctx,true,vec![egui::Event::PointerMoved(a),primary(a,true),egui::Event::PointerMoved(b)]);
        let escape=egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:egui::Modifiers::NONE};
        timeline_test_frame(&mut s,&ctx,true,vec![escape]);
        timeline_test_frame(&mut s,&ctx,true,vec![primary(b,false)]);
        assert_eq!(eye_state(&s),before);assert_eq!(s.session.history().current,history);assert!(s.visibility_paint.is_none());
        timeline_test_frame(&mut s,&ctx,true,vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed:false,repeat:false,modifiers:egui::Modifiers::NONE}]);
        timeline_test_frame(&mut s,&ctx,true,vec![egui::Event::PointerMoved(a),primary(a,true)]);
        let wheel=egui::Event::MouseWheel{unit:egui::MouseWheelUnit::Point,phase:egui::TouchPhase::Move,delta:egui::vec2(0.,-80.),modifiers:Default::default()};
        timeline_test_frame(&mut s,&ctx,true,vec![wheel,egui::Event::PointerMoved(b)]);
        timeline_test_frame(&mut s,&ctx,true,vec![primary(b,false)]);
        assert_eq!(eye_state(&s),before);assert_eq!(s.session.history().current,history);
        timeline_test_frame(&mut s,&ctx,true,vec![]);let rows=eye_rows(&ctx);let a=rows[0].rect.center();let b=rows[2].rect.center();
        timeline_test_frame(&mut s,&ctx,true,vec![egui::Event::PointerMoved(a),primary(a,true)]);
        let revision=s.session.revision();
        s.session.apply(revision,&[Command::Name{layer:rows[0].id.clone(),value:"External edit".into()}]).unwrap();
        timeline_test_frame(&mut s,&ctx,true,vec![egui::Event::PointerMoved(b),primary(b,false)]);
        assert_eq!(eye_state(&s),before);assert_eq!(s.session.history().current,history+1);assert!(s.visibility_paint.is_none());
    }
    #[test]
    fn actual_timeline_scrub_pointer_slow_worker_finishes_intermediate_and_exact_release() {
        for docked in [true,false] {
            let (tx,requests)=mpsc::sync_channel(8);
            let (results,rx)=mpsc::sync_channel(8);
            let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
            let (mut d,_)=aetherflow_headless::primitives::add(&editor::blank(),"cube").unwrap();
            editor::feature(&mut d,"render-engine-properties.v1");
            editor::feature(&mut d,"scene-antialias.v1");editor::feature(&mut d,"scene-quality.v1");
            d.composition_mut().scene_samples=16;
            d.composition_mut().render_engine.preview.scene_reflections=true;
            d.composition_mut().render_engine.preview.reflection_samples=32;
            s.session=Session::new(d.clone()).unwrap();s.sync_fields();
            s.authoring.views.enabled=false;s.ux.prefs.preview_divisor=1;
            s.ux.prefs.smart_viewer_mode=ux::SmartViewerMode::Timeline;
            let ctx=egui::Context::default();
            let ready=|r:&RenderRequest|RenderResult{divisor:r.divisor,view:r.view.clone(),generation:r.generation,
                revision:r.revision,frame:r.frame,session:r.session,started:r.started,priority:r.priority,ticket:r.ticket,
                result:RenderOutcome::Ready(egui::ColorImage::new([1,1],vec![Color32::from_gray(r.frame as u8)]),"virtual worker".into())};
            timeline_test_frame(&mut s,&ctx,docked,vec![]);
            let (range,_,_)=timeline_test_frame(&mut s,&ctx,docked,vec![]);
            s.request_render(&ctx);
            let first=requests.try_recv().unwrap();assert_eq!(first.divisor,4);
            results.send(ready(&first)).unwrap();s.request_render(&ctx);
            s.adaptive_viewport.age_for_test();s.request_render(&ctx);
            let half=requests.try_recv().unwrap();assert_eq!(half.divisor,2);
            results.send(ready(&half)).unwrap();s.request_render(&ctx);
            s.adaptive_viewport.age_for_test();s.request_render(&ctx);
            let full=requests.try_recv().unwrap();assert_eq!(full.divisor,1);
            results.send(ready(&full)).unwrap();s.request_render(&ctx);
            let initial=s.shown;
            let pos=|fraction:f32|egui::pos2(range.left()+range.width()*fraction,band_scrub_rect(range).center().y);
            let a=pos(0.12);
            timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(a),primary(a,true)]);
            s.request_render(&ctx);
            assert!(s.timeline_scrub);
            let old=requests.try_recv().unwrap();assert_eq!(old.divisor,4);
            assert_eq!(old.doc.composition().render_engine.preview.reflection_samples,4);
            for fraction in [0.20,0.29,0.37,0.49,0.58] {
                timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(pos(fraction))]);
                s.request_render(&ctx);
                assert!(s.render_epochs.is_work_current(old.ticket),"held pointer cancelled the admitted slow proxy");
                assert!(requests.try_recv().is_err(),"must coalesce to one admitted frame");
                assert_eq!(s.shown,initial);
            }
            let latest=s.frame;assert_ne!(old.frame,latest);
            results.send(ready(&old)).unwrap();s.request_render(&ctx);
            assert_eq!(s.shown,Some((old.session,old.revision,old.frame)),"display actual completed intermediate even as playhead advances");
            assert!(!s.adaptive_viewport.presented,"intermediate display must not satisfy final-frame refinement");
            let next=requests.try_recv().unwrap();assert_eq!(next.frame,latest);
            assert_ne!(next.ticket,old.ticket);
            assert!(!s.render_epochs.is_work_current(old.ticket));
            // Duplicate obsolete reply cannot overwrite a newer admitted lane.
            results.send(ready(&old)).unwrap();s.request_render(&ctx);assert!(requests.try_recv().is_err());
            assert!(s.render_epochs.is_work_current(next.ticket));
            // Direction reversal remains a latest-frame demand, not an ordered
            // animation queue; the admitted native result can still appear.
            let backwards=pos(0.32);
            timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(backwards)]);
            s.request_render(&ctx);assert!(requests.try_recv().is_err());
            results.send(ready(&next)).unwrap();s.request_render(&ctx);
            assert_eq!(s.shown,Some((next.session,next.revision,next.frame)));
            let reverse=requests.try_recv().unwrap();assert_eq!(reverse.frame,s.frame);
            let end=pos(0.79);
            timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(end),primary(end,false)]);
            s.request_render(&ctx);assert!(!s.timeline_scrub);
            let exact=requests.try_recv().unwrap();assert_eq!(exact.frame,s.frame);
            assert!(!s.render_epochs.is_scope_current(reverse.ticket),"release retires entire held scope");
            let shown=s.shown;
            results.send(ready(&reverse)).unwrap();s.request_render(&ctx);assert_eq!(s.shown,shown);
            results.send(ready(&exact)).unwrap();s.request_render(&ctx);
            assert_eq!(s.shown,Some((exact.session,exact.revision,exact.frame)));
            assert!(s.adaptive_viewport.presented);
            s.adaptive_viewport.age_for_test();s.request_render(&ctx);
            let half=requests.try_recv().unwrap();assert_eq!((half.frame,half.divisor),(exact.frame,2));
            results.send(ready(&half)).unwrap();s.request_render(&ctx);
            s.adaptive_viewport.age_for_test();s.request_render(&ctx);
            let full=requests.try_recv().unwrap();assert_eq!((full.frame,full.divisor),(exact.frame,1));
            assert_eq!(full.doc.composition().scene_samples,16);
            assert_eq!(full.doc.composition().render_engine.preview.reflection_samples,32);
            assert_eq!(full.doc.composition().render_engine.final_render,d.composition().render_engine.final_render);
            results.send(ready(&full)).unwrap();s.request_render(&ctx);
            assert_eq!(s.session.document(),&d);
            assert_eq!(s.shown,Some((full.session,full.revision,full.frame)));
            println!("Actual {} timeline pointer: two intermediate slow-worker poses, reverse, exact released Full; no cancelled live proxy or authored edit.",if docked{"docked"}else{"maximized"});
        }
    }
    #[test]
    fn timeline_playhead_arrow_and_gray_band_capture_in_docked_and_maximized_panels(){
        for docked in [true,false]{
            let mut s=studio();let ctx=egui::Context::default();
            let doc=s.session.snapshot().document;let frames=editor::timeline_frames(&doc).unwrap();
            s.frame=frames/4;
            timeline_test_frame(&mut s,&ctx,docked,vec![]);
            let (range,ruler,arrow)=timeline_test_frame(&mut s,&ctx,docked,vec![]);
            assert_eq!(range.height(),RANGE_HEIGHT);
            assert_eq!(ruler.height(),RULER_HEIGHT);
            assert!(range.height()>ruler.height());
            assert!((range.left()-ruler.left()).abs()<0.01);
            assert!((range.right()-ruler.right()).abs()<0.01);
            assert_eq!(arrow.len(),5);
            let lane=band_scrub_rect(range);
            assert!(arrow.iter().all(|p|lane.contains(*p)));
            let tip=arrow[3];
            let (start,span)=s.timeline_view(&doc);
            assert!((tip.x-frame_x(ruler,s.frame as f64,start,span)).abs()<0.01);
            let edge=egui::pos2(tip.x-5.,lane.top()+5.);
            let revision=s.session.revision();let before=s.frame;
            timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(edge),primary(edge,true)]);
            assert!(s.timeline_scrub,"press the actual painted arrow, not a surrogate strip");
            assert_eq!(s.time_view.scrub_drag.unwrap().owner,ScrubOwner::Band);
            assert_eq!(s.frame,before,"grabbing either arrow edge must not jump");
            let target=egui::pos2(range.left()+range.width()*0.65,ruler.bottom()+40.);
            timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(target)]);
            let expected=frame_at(range,target.x+5.,start,span,frames);
            assert_eq!(s.frame,expected);
            let timestamp=s.last_timeline_scrub;
            timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(target)]);
            assert_eq!(s.last_timeline_scrub,timestamp,"stationary frame does not request another scrub");
            timeline_test_frame(&mut s,&ctx,docked,vec![primary(target,false)]);
            assert_eq!(s.frame,expected);assert!(!s.timeline_scrub);
            assert!(s.time_view.scrub_drag.is_none()&&s.clip_drag.is_none()&&s.key_drag.is_none()
                &&s.layer_drag.is_none()&&s.layer_marquee.is_none()&&s.marker_state.drag.is_none());
            assert_eq!(s.session.revision(),revision);
            // Gray band press seeks immediately; multiple coalesced pointer
            // events in one frame use the latest X, not accumulated deltas.
            let gray=egui::pos2(range.left()+range.width()*0.20,lane.center().y);
            timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(gray),primary(gray,true)]);
            assert_eq!(s.frame,frame_at(range,gray.x,start,span,frames));assert!(s.timeline_scrub);
            let p1=egui::pos2(range.left()+range.width()*0.4,gray.y);
            let p2=egui::pos2(range.left()+range.width()*0.8,gray.y);
            timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(p1),egui::Event::PointerMoved(p2)]);
            assert_eq!(s.frame,frame_at(range,p2.x,start,span,frames));
            timeline_test_frame(&mut s,&ctx,docked,vec![primary(p2,false)]);
            let seek=egui::pos2(ruler.left()+ruler.width()*0.45,ruler.center().y);
            timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(seek),primary(seek,true)]);
            assert_eq!(s.frame,frame_at(ruler,seek.x,start,span,frames));
            assert_eq!(s.time_view.scrub_drag.unwrap().owner,ScrubOwner::Ruler);
            let outside=egui::pos2(ruler.right()+10.,ruler.bottom()+30.);
            timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(outside),primary(outside,false)]);
            assert_eq!(s.frame,frames-1);assert!(!s.timeline_scrub);
            // A new press on the scrollbar reserve cannot steal the playhead.
            let reserve=egui::pos2(ruler.right()+8.,ruler.center().y);
            timeline_test_frame(&mut s,&ctx,docked,vec![egui::Event::PointerMoved(reserve),primary(reserve,true)]);
            timeline_test_frame(&mut s,&ctx,docked,vec![primary(reserve,false)]);
            assert_eq!(s.frame,frames-1);assert!(!s.timeline_scrub);
            assert_eq!(s.session.revision(),revision);
        }
    }
    #[test]
    fn timeline_comp_marker_and_work_area_handles_keep_distinct_input_ownership(){
        let mut s=studio();let ctx=egui::Context::default();
        let doc=s.session.snapshot().document;let frames=editor::timeline_frames(&doc).unwrap();
        s.frame=frames/3;s.add_timeline_marker(false);
        let (_,ruler,_)=timeline_test_frame(&mut s,&ctx,true,vec![]);
        timeline_test_frame(&mut s,&ctx,true,vec![]);
        let doc=s.session.snapshot().document;let (start,span)=s.timeline_view(&doc);
        let x=frame_x(ruler,s.frame as f64,start,span);
        let marker=egui::pos2(x,ruler.top()+5.);
        let rev=s.session.revision();
        timeline_test_frame(&mut s,&ctx,true,vec![egui::Event::PointerMoved(marker),primary(marker,true)]);
        assert!(!s.timeline_scrub,"marker press owns compact ruler hit");
        let dest=egui::pos2(x+40.,marker.y);
        timeline_test_frame(&mut s,&ctx,true,vec![egui::Event::PointerMoved(dest)]);
        timeline_test_frame(&mut s,&ctx,true,vec![primary(dest,false)]);
        assert_eq!(s.session.revision(),rev+1);
        assert!(!s.timeline_scrub);
        let doc=s.session.snapshot().document;
        let first=frames/5;let last=frames*3/4;s.set_work_area(&doc,first,last);
        let (range,_,_)=timeline_test_frame(&mut s,&ctx,true,vec![]);
        timeline_test_frame(&mut s,&ctx,true,vec![]);
        let handle=egui::pos2(frame_x(range,first as f64,start,span),range.bottom()-4.);
        assert!(handle.y>band_scrub_rect(range).bottom());
        let before=s.frame;let rev=s.session.revision();
        timeline_test_frame(&mut s,&ctx,true,vec![egui::Event::PointerMoved(handle),primary(handle,true)]);
        assert!(!s.timeline_scrub);
        let dest=egui::pos2(handle.x+30.,handle.y);
        timeline_test_frame(&mut s,&ctx,true,vec![egui::Event::PointerMoved(dest)]);
        timeline_test_frame(&mut s,&ctx,true,vec![primary(dest,false)]);
        assert_eq!(s.session.revision(),rev+1);assert_eq!(s.frame,before);
        let (a,b)=work_area(&s.session.snapshot().document);assert!(a>first);assert_eq!(b,last);
    }

    #[test]
    fn divider_can_clip_columns_with_modes_visible() {
        let mut s = studio();
        s.ux.show_modes = true;
        s.ux.prefs.timeline_width = 35.;
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 450.),
                )),
                ..Default::default()
            },
            |ui| {
                let d = s.session.snapshot().document;
                s.timeline_panel(ui, &ctx, &d);
            },
        );
        assert_eq!(s.ux.prefs.timeline_width, 35.);
        assert!(s.ux.timeline_ruler.unwrap().left() < 100.);
        out.textures_delta.clear();
    }
    #[test]
    fn work_area_hover_keeps_tooltip_and_trim_handles_on_distinct_layers() {
        let mut s = studio();
        let doc = s.session.snapshot().document;
        let ctx = egui::Context::default();
        let mut pointer = None;
        let mut seen_tooltip = false;
        for tick in 0..5 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900., 280.),
                    )),
                    time: Some(f64::from(tick) * 0.6),
                    events: if tick == 1 {
                        vec![egui::Event::PointerMoved(pointer.unwrap())]
                    } else {
                        vec![]
                    },
                    ..Default::default()
                },
                |ui| { s.timeline_range_strip(ui, &doc, 80.); },
            );
            out.textures_delta.clear();
            if tick == 0 {
                pointer = out.shapes.iter().find_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(shape) if shape.fill == Color32::from_rgb(18, 21, 27) => {
                        Some(shape.rect.center())
                    }
                    _ => None,
                });
            }
            seen_tooltip |= out.shapes.iter().any(|clipped| {
                matches!(&clipped.shape, egui::Shape::Text(text) if text.galley.text().starts_with("Work area:"))
            });
        }
        assert!(
            seen_tooltip,
            "the actual work-area tooltip must open on hover"
        );
        assert_eq!(s.session.document(), &doc);
    }

    #[test]
    fn work_area_strip_seeks_on_press_and_scrubs_without_changing_range() {
        let mut studio = studio();
        let ctx = egui::Context::default();
        studio.alpha.item_view = true;
        studio.alpha.item_frame = 11;
        let mut run = |events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800., 100.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let doc = studio.session.snapshot().document;
                    studio.timeline_range_strip(ui, &doc, 80.);
                },
            );
            out.textures_delta.clear();
            let rect = out
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(shape) if shape.fill == Color32::from_rgb(18, 21, 27) => {
                        Some(shape.rect)
                    }
                    _ => None,
                })
                .unwrap();
            (rect, studio.frame, studio.session.revision())
        };
        let (rect, _, revision) = run(vec![]);
        let start = egui::pos2(rect.left() + rect.width() * 0.25, rect.center().y);
        let finish = egui::pos2(rect.left() + rect.width() * 0.75, rect.center().y);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let (_, starting_frame, _) =
            run(vec![egui::Event::PointerMoved(start), button(start, true)]);
        assert!(starting_frame > 0);
        let (_, scrubbed_frame, _) = run(vec![egui::Event::PointerMoved(finish)]);
        assert!(scrubbed_frame > starting_frame);
        let (_, released, after) = run(vec![button(finish, false)]);
        assert_eq!(released, scrubbed_frame);
        assert_eq!(revision, after);
        assert!(!studio.alpha.item_view);
        assert_eq!(studio.alpha.item_frame, 11);
    }

    #[test]
    fn work_area_hover_tooltip_uses_a_distinct_id_from_trim_handles() {
        let mut studio = studio();
        let ctx = egui::Context::default();
        ctx.set_theme(egui::ThemePreference::Dark);
        ctx.style_mut_of(egui::Theme::Dark, |s| {
            s.interaction.tooltip_delay = 0.;
            s.interaction.show_tooltips_only_when_still = false;
        });
        let mut pointer = None;
        let mut tooltip_seen = false;
        for frame in 0..6 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    time: Some(frame as f64),
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(800., 100.),
                    )),
                    events: pointer
                        .map(|p| vec![egui::Event::PointerMoved(p)])
                        .unwrap_or_default(),
                    ..Default::default()
                },
                |ui| {
                    let doc = studio.session.snapshot().document;
                    studio.timeline_range_strip(ui, &doc, 80.);
                },
            );
            if pointer.is_none() {
                pointer = out.shapes.iter().find_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(r) if r.fill == Color32::from_rgb(18, 21, 27) => {
                        Some(r.rect.center())
                    }
                    _ => None,
                });
            }
            tooltip_seen|=out.shapes.iter().any(|clipped|matches!(&clipped.shape,egui::Shape::Text(t)if t.galley.text().contains("Work area:")));
            out.textures_delta.clear();
        }
        assert!(pointer.is_some());
        assert!(
            tooltip_seen,
            "Exercise the real hover tooltip, rather than only constructing its widget IDs"
        );
        assert_eq!(studio.session.revision(), 0);
    }
    #[test]
    fn work_area_persists_undoes_and_defaults_export() {
        let mut s = studio();
        let before = s.session.snapshot().document;
        s.set_work_area(&before, 12, 35);
        assert_eq!(work_area(&s.session.snapshot().document), (12, 35));
        s.dispatch("export", &egui::Context::default());
        assert_eq!((s.export_first, s.export_last), (12, 35));
        s.export_dialog = false;
        s.history(false);
        assert_eq!(s.session.snapshot().document, before);
    }
    #[test]
    fn shortened_composition_clamps_work_area_and_missing_defaults_full() {
        let mut d = editor::demo();
        let end = editor::timeline_frames(&d).unwrap() - 1;
        assert_eq!(work_area(&d), (0, end));
        let id = d.composition().id.clone();
        d.extensions
            .insert(WORK_AREA.into(), serde_json::json!({id:[end+10,end+20]}));
        assert_eq!(work_area(&d), (end, end));
    }
    #[test]
    fn graph_toggle_preserves_layer_names_columns_and_expanded_properties() {
        let mut s = studio();
        s.ux.property_filter = "position".into();
        s.expanded_layers.insert(s.selected.clone());
        let ctx = egui::Context::default();
        let mut samples = Vec::new();
        for graph in [false, false, true, true, false, false] {
            s.authoring.graph = graph;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1100., 650.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let doc = s.session.snapshot().document;
                    s.timeline_panel(ui, &ctx, &doc);
                },
            );
            out.textures_delta.clear();
            let labels: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|shape| {
                    if let egui::Shape::Text(t) = &shape.shape {
                        let text = t.galley.text();
                        ([
                            "Moving violet",
                            "Midnight background",
                            "Position X",
                            "Position Y",
                        ]
                        .contains(&text))
                        .then_some((text.to_owned(), t.pos))
                    } else {
                        None
                    }
                })
                .collect();
            samples.push(labels);
        }
        assert!(
            samples[1].len() >= 3,
            "expected layer and expanded property labels: {:?}",
            samples[1]
        );
        assert_eq!(samples[1], samples[3]);
        assert_eq!(samples[1], samples[5]);
    }
    #[test]
    fn split_graph_retains_layer_space_and_ruler_and_drop_target() {
        let mut s = studio();
        s.authoring.graph = true;
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1100., 450.),
                )),
                ..Default::default()
            },
            |ui| {
                let doc = s.session.snapshot().document;
                s.timeline_panel(ui, &ctx, &doc);
            },
        );
        out.textures_delta.clear();
        assert!(s.authoring.graph_plot.unwrap().left() > 340.);
        assert!(s.timeline_drop.width() > 900.);
        assert_eq!(
            s.ux.timeline_ruler.unwrap().left(),
            s.authoring.graph_plot.unwrap().left()
        );
        out.textures_delta.clear();
    }
}
