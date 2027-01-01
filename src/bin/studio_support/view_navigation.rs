use super::*;

/// A temporary hand gesture is a viewport-only operation in egui logical
/// points. It never changes the active authoring tool or camera/object data.
/// Canvas owners register their actual clipped image viewport each frame;
/// the input router uses the previous visible frame before transport runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HandTap { Timeline, Item, Node, None }
#[derive(Clone, Copy)]
struct HandTarget { owner:egui::Id, viewport:Rect, layer:egui::LayerId, tap:HandTap, frame:u64 }
#[derive(Clone, Copy)]
struct Armed { owner:egui::Id, tap:HandTap, used:bool }
#[derive(Clone, Copy)]
struct Captured { owner:egui::Id, previous:egui::Pos2, pan:bool }
#[derive(Clone, Default)]
struct SpaceHand {
    targets:Vec<HandTarget>,
    armed:Option<Armed>,
    captured:Option<Captured>,
    routed:Option<u64>,
    blocked_frame:Option<egui::Id>,
    delta:Option<(egui::Id,Vec2)>,
    pointer:Option<egui::Pos2>,
}
fn hand_id()->egui::Id {egui::Id::new("native-space-hand-router-v1")}
fn valid_target(ctx:&egui::Context,t:&HandTarget,p:egui::Pos2)->bool {
    t.viewport.contains(p) && ctx.layer_id_at(p)==Some(t.layer)
}

/// Runs before transport/global shortcuts and before authoring widgets.
/// Consumes only the hand-owned primary press/motion/release and plain Space
/// events; button release must match the captured primary button. Releasing
/// Space early ends movement but the paired pointer release remains owned.
pub(super) fn route_space_hand(ctx:&egui::Context,enabled:bool,blocked:bool)->Option<HandTap>{
    let frame=ctx.cumulative_frame_nr();
    let mut state=ctx.data_mut(|d|d.get_temp::<SpaceHand>(hand_id())).unwrap_or_default();
    if state.routed==Some(frame){return None;}
    state.routed=Some(frame);
    state.blocked_frame=None;
    state.delta=None;
    state.targets.retain(|t|t.frame.saturating_add(1)>=frame);
    let focused=ctx.input(|i|i.focused);
    if !enabled || blocked || !focused {
        // Do not steal Space from typing/dialogs. A lost-focus capture must
        // never resume when the keyboard or mouse comes back.
        state.blocked_frame=state.captured.map(|d|d.owner).or(state.armed.map(|a|a.owner));
        state.armed=None;
        state.captured=None;
        state.pointer=ctx.pointer_hover_pos();
        ctx.data_mut(|d|d.insert_temp(hand_id(),state));
        return None;
    }
    let events=ctx.input(|i|i.events.clone());
    let mut primary=events.iter().find_map(|event| match event {
        egui::Event::PointerButton{button:egui::PointerButton::Primary,pressed,..}=>Some(!pressed),
        _=>None,
    }).unwrap_or_else(||ctx.input(|i|i.pointer.primary_down()));
    let mut point=state.pointer.or_else(||ctx.pointer_hover_pos());
    let mut kept=Vec::with_capacity(events.len());
    let mut tap=None;
    let accumulate=|state:&mut SpaceHand,owner:egui::Id,d:Vec2|{
        if let Some((id,delta))=&mut state.delta {
            if *id==owner {*delta+=d;}
        }else{state.delta=Some((owner,d));}
    };
    for event in events {
        let mut keep=true;
        match &event {
            egui::Event::PointerMoved(pos)=>{
                point=Some(*pos);
                if let Some(mut drag)=state.captured {
                    if drag.pan{accumulate(&mut state,drag.owner,*pos-drag.previous);}
                    drag.previous=*pos;
                    state.captured=Some(drag);
                    state.blocked_frame=Some(drag.owner);
                    keep=false;
                }
            }
            egui::Event::Key{key:egui::Key::Space,pressed:true,repeat,modifiers,..}
                if *modifiers==egui::Modifiers::NONE=>{
                if state.armed.is_some() || state.captured.is_some(){keep=false;}
                else if !*repeat {
                    if let Some(target)=point.and_then(|p|state.targets.iter().rev().find(|t|valid_target(ctx,t,p))).copied(){
                        keep=false;
                        // Never steal an already-down authoring gesture.
                        if !primary {
                            state.armed=Some(Armed{owner:target.owner,tap:target.tap,used:false});
                            state.blocked_frame=Some(target.owner);
                        }
                    }
                }
            }
            egui::Event::Key{key:egui::Key::Space,pressed:false,..}
                if state.armed.is_some() || state.captured.is_some()=>{
                keep=false;
                if let Some(armed)=state.armed.take(){
                    state.blocked_frame=Some(armed.owner);
                    if !armed.used && state.captured.is_none()
                        && state.targets.iter().any(|t|t.owner==armed.owner){
                        tap=Some(armed.tap);
                    }
                }
                if let Some(drag)=&mut state.captured {drag.pan=false;}
            }
            egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers,..}=>{
                point=Some(*pos);primary=*pressed;
                if *pressed {
                    if let Some(armed)=&mut state.armed {
                        armed.used=true;
                        if *modifiers==egui::Modifiers::NONE {
                            if let Some(target)=state.targets.iter().rev().find(|t|valid_target(ctx,t,*pos)).copied(){
                                armed.owner=target.owner;
                                state.captured=Some(Captured{owner:target.owner,previous:*pos,pan:true});
                                state.blocked_frame=Some(target.owner);
                                keep=false;
                            }
                        }
                    }
                }else if let Some(drag)=state.captured.take(){
                    if drag.pan {accumulate(&mut state,drag.owner,*pos-drag.previous);}
                    state.blocked_frame=Some(drag.owner);
                    keep=false;
                }
            }
            egui::Event::WindowFocused(false)=>{
                state.blocked_frame=state.captured.map(|d|d.owner).or(state.armed.map(|a|a.owner));
                state.armed=None;state.captured=None;tap=None;
            }
            egui::Event::Key{key:egui::Key::Escape,pressed:true,..} if state.armed.is_some()||state.captured.is_some()=>{
                state.blocked_frame=state.captured.map(|d|d.owner).or(state.armed.map(|a|a.owner));
                state.armed=None;
                if let Some(d)=&mut state.captured{d.pan=false;}
                tap=None;
                keep=false;
            }
            _=>(),
        }
        if keep{kept.push(event);}
    }
    // Missing release events (e.g. backend focus transitions) may not
    // fabricate a tap or leave an active drag latched.
    if state.captured.is_some() && !ctx.input(|i|i.pointer.primary_down()) {
        state.blocked_frame=state.captured.take().map(|d|d.owner).or(state.blocked_frame);
    }
    if state.armed.is_some() && !ctx.input(|i|i.key_down(egui::Key::Space)) {
        state.blocked_frame=state.armed.take().map(|a|a.owner).or(state.blocked_frame);
    }
    if state.delta.is_some() || state.blocked_frame.is_some(){ctx.request_repaint();}
    state.pointer=ctx.pointer_hover_pos().or(point);
    ctx.input_mut(|i|i.events=kept);
    ctx.data_mut(|d|d.insert_temp(hand_id(),state));
    tap.filter(|t|*t!=HandTap::None)
}
pub(super) struct HandFrame {pub busy:bool,pub delta:Vec2}
/// Draw-site registration and one-time extraction of the owning canvas's
/// screen-point pan delta. Busy applies to neighboring canvases too so no
/// other viewport interprets the captured pointer as object/mask input.
pub(super) fn space_hand_canvas(ui:&egui::Ui,viewport:Rect,salt:impl std::hash::Hash+std::fmt::Debug,tap:HandTap)->HandFrame{
    let ctx=ui.ctx();
    let frame=ctx.cumulative_frame_nr();
    let owner=ui.id().with(("space-hand",salt));
    let (busy,grabbing,owned,delta)=ctx.data_mut(|data|{
        let mut state=data.get_temp::<SpaceHand>(hand_id()).unwrap_or_default();
        state.targets.retain(|t|t.owner!=owner && t.frame.saturating_add(1)>=frame);
        state.targets.push(HandTarget{owner,viewport:viewport.intersect(ui.clip_rect()),layer:ui.layer_id(),tap,frame});
        let active=state.armed.map(|a|a.owner);
        let drag=state.captured.map(|d|d.owner);
        let owned=active==Some(owner)||drag==Some(owner)||state.blocked_frame==Some(owner);
        let busy=active.is_some()||drag.is_some()||state.blocked_frame.is_some();
        let delta=if state.delta.is_some_and(|(id,_)|id==owner){state.delta.take().unwrap().1}else{Vec2::ZERO};
        data.insert_temp(hand_id(),state);
        (busy,drag==Some(owner),owned,delta)
    });
    if owned{ctx.set_cursor_icon(if grabbing{egui::CursorIcon::Grabbing}else{egui::CursorIcon::Grab});}
    HandFrame{busy,delta}
}

/// None means checker; a real opaque RGB is display-only solid.
pub(super) fn backdrop(checker:Option<bool>,color:Option<[u8;3]>)->Option<[u8;3]>{
    match checker {Some(true)=>None,Some(false)=>Some(color.unwrap_or([0,0,0])),None=>color}
}
pub(super) fn backdrop_button(ui:&mut egui::Ui,checker:&mut Option<bool>,color:Option<[u8;3]>)->egui::Response{
    let grid=backdrop(*checker,color).is_none();
    let response=icons::viewer_tool_button(ui,icons::Icon::Transparency,grid,"Transparency grid / composition viewer background");
    if response.clicked(){
        *checker=Some(!grid);
        ui.ctx().request_repaint();
    }
    response
}
const CHECKER_TILE:f32=12.;
/// The grid is in logical screen points anchored to the entire displayed
/// image, never to a reduced GPU texture, crop, or zoom-dependent source pixel.
#[cfg(test)]
fn checker_cells(image:Rect,clip:Rect)->impl Iterator<Item=(Rect,bool)>{
    let first_x=((clip.left()-image.left())/CHECKER_TILE).floor() as i32;
    let first_y=((clip.top()-image.top())/CHECKER_TILE).floor() as i32;
    let last_x=((clip.right()-image.left())/CHECKER_TILE).ceil() as i32;
    let last_y=((clip.bottom()-image.top())/CHECKER_TILE).ceil() as i32;
    (first_y..last_y).flat_map(move|y|(first_x..last_x).map(move|x|(
        Rect::from_min_size(image.min+egui::vec2(x as f32*CHECKER_TILE,y as f32*CHECKER_TILE),Vec2::splat(CHECKER_TILE)).intersect(clip),
        (x+y).rem_euclid(2)==0)))
}
pub(super) fn paint_backdrop(painter:&egui::Painter,image:Rect,solid:Option<[u8;3]>){
    let clip=image.intersect(painter.clip_rect());
    if !clip.is_positive()||!clip.is_finite(){return;}
    if let Some([r,g,b])=solid{painter.rect_filled(clip,0.,Color32::from_rgb(r,g,b));return;}
    // A single nearest-repeat 2x2 texture, not thousands of per-tile
    // rectangles on every drag repaint. One logical checker tile is 12pt.
    let ctx=painter.ctx();
    let id=egui::Id::new("screen-space-viewer-checker-v1");
    let texture=ctx.data(|d|d.get_temp::<egui::TextureHandle>(id)).unwrap_or_else(||{
        let dark=Color32::from_gray(97);let light=Color32::from_gray(118);
        let tile=egui::ColorImage::new([2,2],vec![dark,light,light,dark]);
        let texture=ctx.load_texture("screen-space viewer checker",tile,egui::TextureOptions::NEAREST_REPEAT);
        ctx.data_mut(|d|d.insert_temp(id,texture.clone()));
        texture
    });
    let uv=checker_uv(image,clip);
    painter.image(texture.id(),clip,uv,Color32::WHITE);
}
fn checker_uv(image:Rect,clip:Rect)->Rect{
    let span=2.*CHECKER_TILE;
    Rect::from_min_max(egui::pos2((clip.left()-image.left())/span,(clip.top()-image.top())/span),
        egui::pos2((clip.right()-image.left())/span,(clip.bottom()-image.top())/span))
}
pub(super) fn source_background(doc:&Document,source:Option<&str>)->Option<[u8;3]>{
    if let Some(id)=source.filter(|id|doc.compositions.iter().any(|c|c.id==*id)){
        return project_properties::background_for(doc,id);
    }
    doc.active_composition.as_deref().or_else(||doc.compositions.first().map(|c|c.id.as_str())).and_then(|id|project_properties::background_for(doc,id))
}

pub struct Navigation {
    pub zoom: f32,
    pub pan: Vec2,
    pub drag: Option<(egui::Pos2, bool)>,
    pub viewport: Option<(Rect, egui::LayerId)>,
}
impl Default for Navigation {
    fn default() -> Self {
        Self {
            zoom: 1.,
            pan: Vec2::ZERO,
            drag: None,
            viewport: None,
        }
    }
}
impl Navigation {
    pub fn show_native(
        &mut self,
        ui: &mut egui::Ui,
        texture: egui::TextureId,
        size: Vec2,
        tool: alpha::Tool,
        show_rulers: bool,
    ) -> (Rect, Rect, Rect, f32) {
        self.show_native_backdrop(ui,texture,size,tool,show_rulers,None)
    }
    pub(super) fn show_native_backdrop(
        &mut self,ui:&mut egui::Ui,texture:egui::TextureId,size:Vec2,
        tool:alpha::Tool,show_rulers:bool,solid:Option<[u8;3]>,
    )->(Rect,Rect,Rect,f32){
        if self.zoom == 0. {
            self.zoom = 1.;
        }
        let outer = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        let viewport = super::rulers::content(outer, show_rulers);
        ui.allocate_rect(outer, egui::Sense::hover());
        self.viewport = Some((viewport, ui.layer_id()));
        self.interact_for(ui,viewport,tool,"item-viewer",HandTap::Item);
        let fit = (viewport.width() / size.x).min(viewport.height() / size.y);
        let target = Rect::from_center_size(viewport.center() + self.pan, size * fit * self.zoom);
        let painter = ui
            .painter()
            .with_clip_rect(viewport.intersect(ui.clip_rect()));
        painter.rect_filled(viewport, 0., Color32::from_gray(16));
        let visible = target.intersect(viewport);
        if visible.is_positive() {
            paint_backdrop(&painter,target,solid);
            painter.image(
                texture,
                target,
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                Color32::WHITE,
            );
            painter.rect_stroke(
                target,
                0.,
                egui::Stroke::new(1., Color32::from_gray(92)),
                egui::StrokeKind::Inside,
            );
        }
        (outer, viewport, target, fit * self.zoom)
    }
    pub fn interact(&mut self, ui: &egui::Ui, viewport: Rect, tool: alpha::Tool) -> bool {
        self.interact_for(ui,viewport,tool,"source-navigation",HandTap::None)
    }
    pub(super) fn interact_for(&mut self,ui:&egui::Ui,viewport:Rect,tool:alpha::Tool,salt:impl std::hash::Hash+std::fmt::Debug,tap:HandTap)->bool {
        let hand=space_hand_canvas(ui,viewport,salt,tap);
        self.pan+=hand.delta;
        self.viewport=Some((viewport,ui.layer_id()));
        if hand.busy {
            self.drag=None;
            return true;
        }
        self.interact_inner(ui,viewport,tool)
    }

    pub(super) fn interact_without_hand(&mut self,ui:&egui::Ui,viewport:Rect,tool:alpha::Tool)->bool{
        self.interact_inner(ui,viewport,tool)
    }
    fn interact_inner(
        &mut self,
        ui: &egui::Ui,
        viewport: Rect,
        tool: alpha::Tool,
    ) -> bool {
        if self.zoom == 0. {
            self.zoom = 1.;
        }
        self.viewport = Some((viewport, ui.layer_id()));
        let was_drag = self.drag.is_some();
        let ctx = ui.ctx();
        if let Some(pos) = ctx
            .pointer_hover_pos()
            .filter(|p| viewport.contains(*p) && ctx.layer_id_at(*p) == Some(ui.layer_id()))
        {
            let delta = ctx.input_mut(|i| {
                let d = i.smooth_scroll_delta.y;
                i.smooth_scroll_delta = Vec2::ZERO;
                d
            });
            self.zoom_at(viewport, pos, delta * 0.003);
        }
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    modifiers,
                    ..
                } if viewport.contains(pos) && ctx.layer_id_at(pos) == Some(ui.layer_id()) => {
                    if button == egui::PointerButton::Middle {
                        self.drag = Some((pos, false));
                    } else if button == egui::PointerButton::Primary {
                        if tool == alpha::Tool::Hand {
                            self.drag = Some((pos, false));
                        } else if tool == alpha::Tool::Zoom {
                            self.zoom_at(viewport, pos, if modifiers.shift { -0.2 } else { 0.2 });
                        }
                    }
                }
                egui::Event::PointerMoved(pos) => {
                    if let Some((previous, zoom)) = self.drag {
                        if zoom {
                            self.zoom_at(viewport, pos, (previous.y - pos.y) * 0.01);
                        } else {
                            self.pan += pos - previous;
                        }
                        self.drag = Some((pos, zoom));
                    }
                }
                egui::Event::PointerButton { pressed: false, .. }
                | egui::Event::WindowFocused(false) => self.drag = None,
                _ => (),
            }
        }
        was_drag || self.drag.is_some() || matches!(tool, alpha::Tool::Hand | alpha::Tool::Zoom)
    }
    fn zoom_at(&mut self, viewport: Rect, pos: egui::Pos2, delta: f32) {
        let old = self.zoom;
        self.zoom = (old * delta.exp()).clamp(0.1, 8.);
        let relative = pos - viewport.center();
        self.pan = relative - (relative - self.pan) * (self.zoom / old);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checker_grid_invariant_under_adaptive_texture_extent_and_detail_crop(){
        let image=Rect::from_min_size(egui::pos2(23.25,17.5),egui::vec2(192.,108.));
        let full=checker_cells(image,image).collect::<Vec<_>>();
        assert_eq!(full.len(),16*9);
        assert!(full.iter().all(|(r,_)|(r.width()-12.).abs()<1e-5&&(r.height()-12.).abs()<1e-5));
        // Canvas coordinates are authored/fit/zoom, not the texture extent.
        // A quarter-resolution texture and a full one occupy this same rect.
        let output=[192,96,48];
        for _extent in output {assert_eq!(checker_cells(image,image).collect::<Vec<_>>(),full);}
        let crop=Rect::from_min_size(image.min+egui::vec2(15.,19.),egui::vec2(52.,47.));
        let actual=checker_cells(image,crop).collect::<Vec<_>>();
        let expected=full.iter().filter_map(|(r,v)|{let a=r.intersect(crop);a.is_positive().then_some((a,*v))}).collect::<Vec<_>>();
        assert_eq!(actual,expected);
        let uv=checker_uv(image,crop);
        assert_eq!(uv.min,egui::pos2(15./24.,19./24.));
        assert_eq!(uv.max,egui::pos2(67./24.,66./24.));
        let zoomed=Rect::from_min_size(image.min,image.size()*2.);
        assert_eq!(checker_cells(zoomed,Rect::from_min_size(zoomed.min,image.size())).collect::<Vec<_>>(),full);
    }
    #[test]
    fn actual_shared_viewer_paints_same_checker_for_replaced_texture_and_click_toggles(){
        let ctx=egui::Context::default();let mut nav=Navigation::default();
        let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(360.,260.));
        let mut mode=None;let mut button=Rect::NOTHING;
        let mut draw=|nav:&mut Navigation,mode:&mut Option<bool>,texture:u64,events:Vec<egui::Event>|{
            let result=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused:true,..Default::default()},|ui|{
                button=backdrop_button(ui,mode,Some([11,22,33])).rect;
                nav.show_native_backdrop(ui,egui::TextureId::Managed(texture),egui::vec2(192.,108.),alpha::Tool::Select,false,backdrop(*mode,Some([11,22,33])));
            });
            let checker_id=ctx.data(|d|d.get_temp::<egui::TextureHandle>(egui::Id::new("screen-space-viewer-checker-v1"))).map(|t|t.id());
            let cells=result.shapes.into_iter().filter_map(|s|if let egui::Shape::Mesh(m)=s.shape{(Some(m.texture_id)==checker_id).then_some(m.vertices.clone())}else{None}).collect::<Vec<_>>();
            (button,cells)
        };
        let (button,_)=draw(&mut nav,&mut mode,21,vec![]);
        let pos=button.center();
        let event=|pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE};
        draw(&mut nav,&mut mode,21,vec![egui::Event::PointerMoved(pos),event(true)]);
        let (_,full)=draw(&mut nav,&mut mode,21,vec![event(false)]);
        assert_eq!(mode,Some(true));assert_eq!(full.len(),1,"single tiled checker mesh");
        let (_,quarter)=draw(&mut nav,&mut mode,93,vec![]);
        assert_eq!(full,quarter,"replacement adaptive texture must not alter any painted checker cell");
        draw(&mut nav,&mut mode,93,vec![egui::Event::PointerMoved(pos),event(true)]);
        let (_,solid)=draw(&mut nav,&mut mode,93,vec![event(false)]);
        assert_eq!(mode,Some(false));assert!(solid.is_empty());
    }
    #[test]
    fn backdrop_selection_respects_legacy_and_actual_source_comp(){
        let mut doc=editor::blank();let a=doc.composition().id.clone();
        let mut b=doc.composition().clone();b.id="other-comp".into();doc.compositions.push(b);
        project_properties::set_background(&mut doc,&a,Some([10,20,30]));
        project_properties::set_background(&mut doc,"other-comp",Some([60,70,80]));
        assert_eq!(source_background(&doc,None),Some([10,20,30]));
        assert_eq!(source_background(&doc,Some("other-comp")),Some([60,70,80]));
        assert_eq!(backdrop(None,None),None);
        assert_eq!(backdrop(None,Some([10,20,30])),Some([10,20,30]));
        assert_eq!(backdrop(Some(true),Some([10,20,30])),None);
        assert_eq!(backdrop(Some(false),None),Some([0,0,0]));
        project_properties::set_background(&mut doc,"other-comp",None);
        assert_eq!(source_background(&doc,Some("other-comp")),None,"do not borrow active comp's color for independent source");
        assert_eq!(source_background(&doc,Some("static-footage")),Some([10,20,30]));
    }
    #[test]
    fn space_hand_image_viewer_captures_primary_only_and_defers_tap(){
        let ctx=egui::Context::default();
        let mut nav=Navigation{zoom:2.,..Default::default()};
        let mut taps=vec![];
        let screen=Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(600.,400.));
        let mut draw=|nav:&mut Navigation,events,focused:bool,blocked:bool|{
            let mut out=ctx.run_ui(egui::RawInput{screen_rect:Some(screen),events,focused,..Default::default()},|ui|{
                if let Some(tap)=route_space_hand(&ctx,true,blocked){taps.push(tap);}
                nav.show_native(ui,egui::TextureId::Managed(0),egui::vec2(240.,160.),alpha::Tool::Select,false);
            });
            out.textures_delta.clear();
        };
        let key=|pressed|egui::Event::Key{key:egui::Key::Space,physical_key:Some(egui::Key::Space),pressed,repeat:false,modifiers:egui::Modifiers::NONE};
        let button=|pos,button,pressed|egui::Event::PointerButton{pos,button,pressed,modifiers:egui::Modifiers::NONE};
        let p=egui::pos2(150.,140.);
        draw(&mut nav,vec![egui::Event::PointerMoved(p)],true,false);
        draw(&mut nav,vec![key(true),button(p,egui::PointerButton::Primary,true)],true,false);
        let middle=p+egui::vec2(18.,7.);
        draw(&mut nav,vec![egui::Event::PointerMoved(middle),button(middle,egui::PointerButton::Secondary,false)],true,false);
        let final_pos=p+egui::vec2(37.,-11.);
        draw(&mut nav,vec![button(final_pos,egui::PointerButton::Primary,false),key(false)],true,false);
        assert_eq!(nav.pan,egui::vec2(37.,-11.));
        assert_eq!(nav.zoom,2.);
        draw(&mut nav,vec![key(true)],true,false);
        draw(&mut nav,vec![key(false)],true,false);
        // Releasing Space first ends panning, but still captures that
        // primary release rather than leaking a click into a source viewer.
        draw(&mut nav,vec![key(true),button(final_pos,egui::PointerButton::Primary,true)],true,false);
        let paused=final_pos+egui::vec2(5.,0.);
        draw(&mut nav,vec![egui::Event::PointerMoved(paused),key(false)],true,false);
        let outside=paused+egui::vec2(90.,80.);
        draw(&mut nav,vec![button(outside,egui::PointerButton::Primary,false)],true,false);
        assert_eq!(nav.pan,egui::vec2(42.,-11.));
        draw(&mut nav,vec![egui::Event::PointerMoved(p),key(true),button(p,egui::PointerButton::Primary,true)],true,false);
        draw(&mut nav,vec![egui::Event::WindowFocused(false)],false,false);
        draw(&mut nav,vec![egui::Event::PointerMoved(outside),button(outside,egui::PointerButton::Primary,false),key(false)],true,false);
        assert_eq!(nav.pan,egui::vec2(42.,-11.));
        draw(&mut nav,vec![egui::Event::PointerMoved(p),key(true),button(p,egui::PointerButton::Primary,true)],true,true);
        draw(&mut nav,vec![button(outside,egui::PointerButton::Primary,false),key(false)],true,true);
        assert_eq!(nav.pan,egui::vec2(42.,-11.));
        drop(draw);
        assert_eq!(taps,vec![HandTap::Item],"Only a clean tap triggers local transport");
    }

    #[test]
    fn zoom_keeps_the_point_under_cursor_stationary_and_clamps() {
        let mut nav = Navigation {
            zoom: 1.,
            pan: egui::vec2(15., -7.),
            ..Default::default()
        };
        let viewport = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(400., 300.));
        let pointer = egui::pos2(280., 110.);
        let before = (pointer - viewport.center() - nav.pan) / nav.zoom;
        nav.zoom_at(viewport, pointer, 0.7);
        let after = (pointer - viewport.center() - nav.pan) / nav.zoom;
        assert!((after - before).length() < 0.001);
        assert!(nav.zoom > 1.);
        nav.zoom_at(viewport, pointer, 100.);
        assert_eq!(nav.zoom, 8.);
        nav.zoom_at(viewport, pointer, -100.);
        assert_eq!(nav.zoom, 0.1);
    }
}
