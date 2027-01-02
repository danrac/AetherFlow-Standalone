//! Editor-only Region Render selection and latest-only native ROI preview.
use super::*;
use egui::Pos2;
use aetherflow_headless::region_render::RegionRect;
use std::sync::atomic::{AtomicBool,Ordering};
#[derive(Clone,Debug,PartialEq,Eq)]
struct Scope{session:u64,composition:String,size:[u32;2]}
#[derive(Clone,Debug,PartialEq,Eq)]
struct Key{scope:Scope,revision:u64,frame:i64,rect:RegionRect}
#[derive(Clone,Copy,Debug)]
enum DragKind{Create,Move,Resize(i8,i8)}
#[derive(Clone,Copy,Debug)]
struct Gesture{original:RegionRect,start:Pos2,kind:DragKind}
struct Job{key:Key,cancel:Arc<AtomicBool>,rx:mpsc::Receiver<Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,String>>}
impl Drop for Job{fn drop(&mut self){self.cancel.store(true,Ordering::Release);}}
#[derive(Default)]
pub(super) struct State{
    pub(super) active:bool,scope:Option<Scope>,rect:Option<RegionRect>,gesture:Option<Gesture>,
    job:Option<Job>,texture:Option<(Key,NativePreviewTexture)>,failed:Option<(Key,String)>,
}
impl State{
    pub(super) fn reset(&mut self)->Option<NativePreviewTexture>{
        self.active=false;self.scope=None;self.rect=None;self.gesture=None;self.job=None;self.failed=None;self.texture.take().map(|(_,t)|t)
    }
    fn begin(&mut self,scope:Scope){
        let [w,h]=scope.size;let lo=[w/4,h/4];let hi=[(w-w/4).max(lo[0]+1),(h-h/4).max(lo[1]+1)];
        self.rect=RegionRect::new(w,h,[lo[0],lo[1],hi[0],hi[1]]).ok();self.scope=Some(scope);self.active=self.rect.is_some();
    }
}
fn screen_rect(rect:RegionRect,origin:Pos2,scale:f32)->Rect{
    let [x0,y0,x1,y1]=rect.pixels();
    Rect::from_min_max(origin+Vec2::new(x0 as f32,y0 as f32)*scale,origin+Vec2::new(x1 as f32,y1 as f32)*scale)
}
fn handles(r:Rect)->[(Pos2,i8,i8);8]{
    [(r.left_top(),-1,-1),(Pos2::new(r.center().x,r.top()),0,-1),(r.right_top(),1,-1),(Pos2::new(r.right(),r.center().y),1,0),
     (r.right_bottom(),1,1),(Pos2::new(r.center().x,r.bottom()),0,1),(r.left_bottom(),-1,1),(Pos2::new(r.left(),r.center().y),-1,0)]
}
fn pixel_point(p:Pos2,origin:Pos2,scale:f32,size:[u32;2])->Pos2{
    Pos2::new(((p.x-origin.x)/scale).clamp(0.,size[0]as f32),((p.y-origin.y)/scale).clamp(0.,size[1]as f32))
}
fn classify(rect:RegionRect,press:Pos2,origin:Pos2,scale:f32)->DragKind{
    let r=screen_rect(rect,origin,scale);
    if let Some((_,x,y))=handles(r).into_iter().filter(|(p,_,_)|p.distance(press)<=8.).min_by(|(a,_,_),(b,_,_)|a.distance(press).total_cmp(&b.distance(press))){DragKind::Resize(x,y)}
    else if r.contains(press){DragKind::Move}else{DragKind::Create}
}
fn apply_drag(g:Gesture,to:Pos2,size:[u32;2])->RegionRect{
    let [w,h]=size;let [x0,y0,x1,y1]=g.original.pixels();let [dx,dy]=[(to.x-g.start.x).round()as i64,(to.y-g.start.y).round()as i64];
    let bound=|value:i64,max:u32|value.clamp(0,i64::from(max))as u32;
    let mut r=[x0,y0,x1,y1];
    match g.kind{
        DragKind::Create=>{
            let ax=g.start.x.round()as i64;let ay=g.start.y.round()as i64;let bx=to.x.round()as i64;let by=to.y.round()as i64;
            r=[bound(ax.min(bx),w-1),bound(ay.min(by),h-1),bound(ax.max(bx),w),bound(ay.max(by),h)];
            r[2]=r[2].max(r[0]+1);r[3]=r[3].max(r[1]+1);
        }
        DragKind::Move=>{
            let width=x1-x0;let height=y1-y0;let x=bound(i64::from(x0)+dx,w-width);let y=bound(i64::from(y0)+dy,h-height);r=[x,y,x+width,y+height];
        }
        DragKind::Resize(x,y)=>{
            if x<0{r[0]=bound(i64::from(x0)+dx,x1-1);}else if x>0{r[2]=bound(i64::from(x1)+dx,w).max(x0+1);}
            if y<0{r[1]=bound(i64::from(y0)+dy,y1-1);}else if y>0{r[3]=bound(i64::from(y1)+dy,h).max(y0+1);}
        }
    }
    RegionRect::new(w,h,r).unwrap()
}
impl State{
    fn input(&mut self,ui:&mut egui::Ui,full:Rect,clip:Rect,size:[u32;2],scale:f32,blocked:bool){
        let Some(rect)=self.rect else{return};
        if self.gesture.is_some()&&ui.input(|i|i.key_pressed(egui::Key::Escape)){
            self.rect=self.gesture.take().map(|g|g.original);ui.ctx().request_repaint();return;
        }
        if blocked{
            if self.gesture.is_some(){self.rect=self.gesture.take().map(|g|g.original);}
            return;
        }
        let response=ui.interact(clip,ui.id().with("native-region-selection"),egui::Sense::click_and_drag());
        if let Some(pos)=response.interact_pointer_pos(){
            if response.drag_started_by(egui::PointerButton::Primary){
                let press=ui.input(|i|i.pointer.press_origin()).unwrap_or(pos);
                if clip.contains(press){self.gesture=Some(Gesture{original:rect,start:pixel_point(press,full.min,scale,size),kind:classify(rect,press,full.min,scale)});}
            }
            if let Some(g)=self.gesture{
                self.rect=Some(apply_drag(g,pixel_point(pos,full.min,scale,size),size));ui.ctx().request_repaint();
            }
        }
        if response.drag_stopped()||(!ui.input(|i|i.pointer.primary_down())&&self.gesture.is_some()){self.gesture=None;ui.ctx().request_repaint();}
    }
}
impl Studio{
    fn region_scope(&self,doc:&Document)->Scope{let c=doc.composition();Scope{session:self.session.session_id(),composition:c.id.clone(),size:[c.width,c.height]}}
    fn region_route_available(&self)->bool{
        !self.playing&&self.cache_intent==preview::CacheIntent::Idle&&!self.composition_tab_suspended()&&!self.alpha.item_view&&!self.smart_viewer_is_node()&&!self.authoring.views.enabled&&!self.viewport_layout&&!self.viewport_wireframe&&self.ramp_pick_viewer.is_none()&&self.gpu_device_lost.is_none()
    }
    pub(super) fn set_region_mode(&mut self,on:bool,ctx:&egui::Context){
        if on&&!self.region_route_available(){return;}
        let old=self.region_viewer.reset();self.release_native_preview(old);
        if on{
            let scope=self.region_scope(self.session.document());
            self.region_viewer.begin(scope);
            // Cancel an ordinary in-flight composition preview, keep its
            // last completed display and RAM cache for restoration.
            self.render_epochs.new_scope();self.render_scope=None;self.requested=None;self.background_requested=None;self.foreground_demand=None;
            self.failed_preview=None;self.suppress_detail_preview();self.scopes.cancel();
        }else{
            self.requested=None;self.foreground_demand=None;
        }
        ctx.request_repaint();
    }
    pub(super) fn region_toolbar(&mut self,ui:&mut egui::Ui){
        let available=self.region_route_available();
        let mut clicked=false;
        ui.add_enabled_ui(available||self.region_viewer.active,|ui|{
            let response=icons::button(ui,icons::Icon::Region,self.region_viewer.active,"Region Render · full-pixel authored Preview; parked original Shaded camera");
            #[cfg(test)] ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("native-region-toolbar-test"),response.rect));
            clicked=response.clicked();
        }).response.on_hover_text("Region Render: drag a rectangle, move its center or resize 8 handles. Native 3D plus ordinary trailing image/text/solid and editor Guide overlays; no playback/RAM/export/scene crop.");
        if clicked{self.set_region_mode(!self.region_viewer.active,ui.ctx());}
    }
    /// Called from the ordinary request route: keep normal full-frame,
    /// RAM and Node/Item caches separate. Disable on incompatible route or
    /// explicit playback, and restore normal request immediately.
    pub(super) fn suppress_full_preview_for_region(&mut self,ctx:&egui::Context,doc:&Document)->bool{
        if !self.region_viewer.active{return false;}
        if !self.region_route_available()||self.region_viewer.scope.as_ref()!=Some(&self.region_scope(doc)){
            self.set_region_mode(false,ctx);return false;
        }
        while self.rx.try_recv().is_ok(){self.stale_count+=1;}
        true
    }
    fn region_tick(&mut self,doc:&Document,ctx:&egui::Context){
        let Some(rect)=self.region_viewer.rect else{return};
        let key=Key{scope:self.region_scope(doc),revision:self.session.revision(),frame:self.frame,rect};
        let blocked=self.region_viewer.gesture.is_some()||self.timeline_scrub||self.dialog_open();
        if let Some(job)=&self.region_viewer.job {
            if blocked||job.key!=key{job.cancel.store(true,Ordering::Release);}
        }
        let ready=self.region_viewer.job.as_ref().and_then(|job|match job.rx.try_recv(){Ok(r)=>Some(r),Err(mpsc::TryRecvError::Disconnected)=>Some(Err("Region worker disconnected".into())),Err(_)=>None});
        if let Some(ready)=ready{
            let job=self.region_viewer.job.take().unwrap();
            if !blocked&&job.key==key&&!job.cancel.load(Ordering::Acquire){
                match ready{
                    Ok(output)=>{
                        let old=self.region_viewer.texture.take().map(|(_,t)|t);self.release_native_preview(old);
                        if let Some(state)=self.gpu_render_state.as_ref(){
                            let id=state.renderer.write().register_native_texture(&state.device,output.view(),eframe::wgpu::FilterMode::Linear);
                            self.region_viewer.texture=Some((key.clone(),NativePreviewTexture{id,output}));
                        }
                    },
                    Err(e)=>self.region_viewer.failed=Some((key.clone(),e)),
                }
            }
        }
        if !blocked&&self.gpu_render_state.is_some()&&self.region_viewer.job.is_none()&&self.region_viewer.texture.as_ref().is_none_or(|(k,_)|k!=&key)&&self.region_viewer.failed.as_ref().is_none_or(|(k,_)|k!=&key){
            // Capture exact current revision, not an earlier UI draw snapshot.
            let snapshot=self.session.snapshot();let time=self.time();
            if snapshot.session_id==key.scope.session&&snapshot.revision==key.revision&&snapshot.document.composition().id==key.scope.composition{
                let (tx,rx)=mpsc::sync_channel(1);let cancel=Arc::new(AtomicBool::new(false));let worker_cancel=cancel.clone();let ctx2=ctx.clone();
                let spawn=std::thread::Builder::new().name("native-3d-region-preview".into()).spawn(move||{
                    let cancelled=||worker_cancel.load(Ordering::Acquire);
                    let doc=snapshot.document;let(degraded,_)=aetherflow_headless::missing_effects::effective_preview(&doc);let doc=degraded.as_ref().unwrap_or(&doc);let output=aetherflow_headless::render::at_time_gpu_preview_region_cancelable(doc,time,rect,&cancelled)
                        .and_then(|frame|aetherflow_headless::gpu_display::prepare_viewer_sized_with_tone(&frame,frame.width(),frame.height(),aetherflow_headless::color_finishing::proof(&doc,&doc.composition().id),aetherflow_headless::color_finishing::display_tone(&doc),&cancelled))
                        .map(Arc::new).map_err(|e|e.to_string());
                    let _=tx.send(output);ctx2.request_repaint();
                });
                match spawn{Ok(_)=>self.region_viewer.job=Some(Job{key,cancel,rx}),Err(e)=>self.region_viewer.failed=Some((key,e.to_string()))}
            }
        }
        if self.region_viewer.job.is_some(){ctx.request_repaint_after(Duration::from_millis(40));}
    }
    pub(super) fn paint_region_viewer(&mut self,ui:&mut egui::Ui,ctx:&egui::Context,doc:&Document,origin:Pos2,size:Vec2,scale:f32,hand_busy:bool){
        let full=Rect::from_min_size(origin,size);let clip=full.intersect(ui.clip_rect());
        if !clip.is_positive()||scale<=0.{return;}
        let scope=self.region_scope(doc);if self.region_viewer.scope.as_ref()!=Some(&scope){self.set_region_mode(false,ctx);return;}
        let blocked=hand_busy||self.dialog_open();self.region_viewer.input(ui,full,clip,scope.size,scale,blocked);
        self.region_tick(doc,ctx);
        let painter=ui.painter();
        let backdrop=view_navigation::backdrop(self.viewer_checker,project_properties::background(doc));
        view_navigation::paint_backdrop(painter,full,backdrop);
        let uv=Rect::from_min_max(Pos2::ZERO,Pos2::new(1.,1.));
        if let Some(base)=self.viewer_preview_texture_id(doc){painter.image(base,full,uv,Color32::WHITE);}
        let Some(region)=self.region_viewer.rect else{return};let r=screen_rect(region,origin,scale);
        for dim in [Rect::from_min_max(full.min,Pos2::new(full.right(),r.top())),Rect::from_min_max(Pos2::new(full.left(),r.bottom()),full.max),
            Rect::from_min_max(Pos2::new(full.left(),r.top()),Pos2::new(r.left(),r.bottom())),Rect::from_min_max(Pos2::new(r.right(),r.top()),Pos2::new(full.right(),r.bottom()))]{
            if dim.is_positive(){painter.rect_filled(dim,0.,Color32::from_black_alpha(130));}
        }
        let key=Key{scope,revision:self.session.revision(),frame:self.frame,rect:region};
        if let Some((_,texture))=self.region_viewer.texture.as_ref().filter(|(k,_)|k==&key){
            view_navigation::paint_backdrop(&painter.with_clip_rect(r.intersect(clip)),full,backdrop);
            painter.image(texture.id,r,uv,Color32::WHITE);
        }
        painter.rect_stroke(r,0.,egui::Stroke::new(1.5,Color32::from_rgb(85,203,237)),egui::StrokeKind::Inside);
        for (p,_,_) in handles(r){painter.rect_filled(Rect::from_center_size(p,Vec2::splat(6.)),0.,Color32::from_rgb(85,203,237));}
        let [w,h]=region.extent();
        let label=if let Some((_,e))=self.region_viewer.failed.as_ref().filter(|(k,_)|k==&key){format!("Region unavailable · {e}")}
            else if self.timeline_scrub||self.region_viewer.gesture.is_some(){format!("Region {w}×{h} · release to render")}
            else if self.region_viewer.texture.as_ref().is_some_and(|(k,_)|k==&key){format!("Region {w}×{h} · Preview passes")}
            else{format!("Region {w}×{h}")};
        let pos=clip.min+Vec2::new(7.,7.);let text=painter.layout_no_wrap(label,egui::FontId::proportional(11.),Color32::WHITE);
        painter.rect_filled(Rect::from_min_size(pos-Vec2::splat(3.),text.size()+Vec2::splat(6.)),2.,Color32::from_black_alpha(220));painter.galley(pos,text,Color32::WHITE);
        self.comp_guides(ui,full);self.paint_user_guides(ui,origin,scale);
        super::transport::viewer_render_activity(ui.painter(),ui.clip_rect(),
            self.region_viewer.job.as_ref().is_some_and(|job|job.key==key&&!job.cancel.load(Ordering::Acquire)));
    }
}


#[cfg(test)]
mod tests{
    use super::*;
    fn input(events:Vec<egui::Event>)->egui::RawInput{egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,Vec2::new(800.,600.))),events,..Default::default()}}
    fn press(pos:Pos2,pressed:bool)->egui::Event{egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:egui::Modifiers::NONE}}
    #[test]
    fn native_region_toolbar_actual_pointer_non_destructive_toggle_and_scope(){
        let(tx,_rx)=mpsc::sync_channel(2);let(_,rx)=mpsc::sync_channel(2);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());let ctx=egui::Context::default();let before=s.session.snapshot();
        let draw=|s:&mut Studio,events|ctx.run_ui(input(events),|ui|s.region_toolbar(ui));
        let _=draw(&mut s,vec![]);
        let click=|s:&mut Studio|{
            let _=draw(s,vec![]);let rect=ctx.data(|d|d.get_temp::<Rect>(egui::Id::new("native-region-toolbar-test"))).unwrap();
            let p=rect.center();let _=draw(s,vec![egui::Event::PointerMoved(p),press(p,true)]);let _=draw(s,vec![press(p,false)]);
        };
        assert!(!s.region_viewer.active);click(&mut s);assert!(s.region_viewer.active);
        assert!(s.suppress_full_preview_for_region(&ctx,&before.document));
        assert_eq!(s.session.document(),&before.document);assert_eq!(s.session.revision(),before.revision);
        click(&mut s);assert!(!s.region_viewer.active);assert!(!s.suppress_full_preview_for_region(&ctx,&before.document));
        click(&mut s);assert!(s.region_viewer.active);s.playing=true;
        assert!(!s.suppress_full_preview_for_region(&ctx,&before.document));assert!(!s.region_viewer.active);
        assert_eq!(s.session.document(),&before.document);
    }
    #[test]
    fn region_and_guide_overlay_coexist_without_document_mutation(){
        let(tx,_)=mpsc::sync_channel(2);let(_,rx)=mpsc::sync_channel(2);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());let ctx=egui::Context::default();
        let d=editor::demo();let id=d.composition().layers[0].id.clone();
        s.session=Session::new(d.clone()).unwrap();s.set_region_mode(true,&ctx);assert!(s.region_viewer.active);
        let guided=aetherflow_headless::guide_layer::set(&d,&id,true).unwrap();s.session=Session::new(guided.clone()).unwrap();
        assert!(!s.suppress_full_preview_for_region(&ctx,&guided));assert!(!s.region_viewer.active);
        s.set_region_mode(true,&ctx);assert!(s.region_viewer.active);assert!(s.suppress_full_preview_for_region(&ctx,&guided));
        assert_eq!(s.session.document(),&guided);
        let before=s.session.revision();let mut hidden=guided.clone();hidden.composition_mut().layers.iter_mut().find(|l|l.id==id).unwrap().visible=false;
        s.session.apply(before,&[aetherflow_headless::session::Command::ReplaceDocument{document:hidden.clone()}]).unwrap();
        assert!(s.suppress_full_preview_for_region(&ctx,&hidden));assert!(s.region_viewer.active);assert_eq!(s.session.document(),&hidden);
    }
    #[test]
    fn actual_region_marquee_move_and_eight_handle_pointer_drags(){
        let ctx=egui::Context::default();let full=Rect::from_min_size(Pos2::new(40.,50.),Vec2::new(200.,160.));let extent=[100,80];
        let mut state=State::default();let scope=Scope{session:1,composition:"comp".into(),size:extent};state.begin(scope);
        let draw=|s:&mut State,events|ctx.run_ui(input(events),|ui|s.input(ui,full,full,extent,2.,false));
        let to_screen=|x:f32,y:f32|full.min+Vec2::new(x,y)*2.;
        let drag=|s:&mut State,from:Pos2,to:Pos2|{
            let _=draw(s,vec![]);let _=draw(s,vec![egui::Event::PointerMoved(from),press(from,true)]);
            let _=draw(s,vec![egui::Event::PointerMoved(to)]);let _=draw(s,vec![press(to,false)]);
        };
        drag(&mut state,to_screen(90.,70.),to_screen(10.,8.));assert_eq!(state.rect.unwrap().pixels(),[10,8,90,70]);
        drag(&mut state,to_screen(50.,40.),to_screen(55.,45.));assert_eq!(state.rect.unwrap().pixels(),[15,13,95,75]);
        for (index,(p,x,y)) in handles(screen_rect(RegionRect::new(100,80,[20,20,70,60]).unwrap(),full.min,2.)).into_iter().enumerate(){
            state.rect=Some(RegionRect::new(100,80,[20,20,70,60]).unwrap());
            drag(&mut state,p,p+Vec2::new(x as f32*10.,y as f32*10.));
            let mut expected=[20,20,70,60];if x<0{expected[0]=15;}if x>0{expected[2]=75;}if y<0{expected[1]=15;}if y>0{expected[3]=65;}
            assert_eq!(state.rect.unwrap().pixels(),expected,"actual handle {index}");
        }
        let old=state.rect.unwrap();let start=screen_rect(old,full.min,2.).center();let target=start+Vec2::new(12.,8.);
        let _=draw(&mut state,vec![egui::Event::PointerMoved(start),press(start,true)]);let _=draw(&mut state,vec![egui::Event::PointerMoved(target)]);
        let _=draw(&mut state,vec![egui::Event::Key{key:egui::Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:egui::Modifiers::NONE}]);
        assert_eq!(state.rect,Some(old));let _=draw(&mut state,vec![press(target,false)]);
    }
}
