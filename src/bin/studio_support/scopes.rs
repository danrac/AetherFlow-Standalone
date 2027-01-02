//! The scopes panel samples only a current, resident composition-output frame.
use super::*;
use aetherflow_headless::gpu_scopes::{self,Data,Mode,Settings,SCOPE_GRID,HISTOGRAM_GRID};
use std::sync::atomic::{AtomicBool,Ordering};

#[derive(Clone,Debug,PartialEq)]
struct Key {frame:ResidentPreviewFrameKey, composition:String, settings:Settings, extent:[u32;2]}
struct Pending {key:Key,cancel:Arc<AtomicBool>,rx:mpsc::Receiver<Result<Data,String>>}
struct Ready {key:Key,data:Data,texture:egui::TextureHandle}
#[derive(Default)]
pub(super) struct State {
    pub(super) open:bool,
    capture:bool,
    settings:Settings,
    pending:Option<Pending>,
    ready:Option<Ready>,
    error:Option<(Key,String)>,
    last_request:Option<Instant>,
}
impl State {
    pub(super) fn cancel(&mut self) {
        if let Some(p)=&self.pending {p.cancel.store(true,Ordering::Release);}
        self.ready=None;self.error=None;
        self.last_request=None;
    }
    pub(super) fn stop(&mut self) {self.capture=false;self.cancel();}
    fn reconcile(&mut self,desired:Option<&Key>) {
        if self.pending.as_ref().is_some_and(|p|desired!=Some(&p.key)) {
            self.pending.as_ref().unwrap().cancel.store(true,Ordering::Release);
        }
        if self.ready.as_ref().is_some_and(|r|desired!=Some(&r.key)){self.ready=None;}
        if self.error.as_ref().is_some_and(|(k,_)|desired!=Some(k)){self.error=None;}
    }
    fn poll(&mut self,desired:Option<&Key>,ctx:&egui::Context) {
        self.reconcile(desired);
        let outcome=self.pending.as_ref().and_then(|p|match p.rx.try_recv(){
            Ok(result)=>Some(result),
            Err(mpsc::TryRecvError::Disconnected)=>Some(Err("Scope worker disconnected".into())),
            Err(mpsc::TryRecvError::Empty)=>None,
        });
        if let Some(outcome)=outcome {
            let p=self.pending.take().unwrap();
            if desired!=Some(&p.key)||p.cancel.load(Ordering::Acquire) {return;}
            match outcome {
                Ok(data) if data.source_extent==p.key.extent && data.settings==p.key.settings=>{
                    let texture=ctx.load_texture("Composition scope density",density_image(&data),egui::TextureOptions::NEAREST);
                    self.ready=Some(Ready{key:p.key,data,texture});
                }
                Ok(_)=>self.error=Some((p.key,"Scope result metadata mismatch".into())),
                Err(e)=>self.error=Some((p.key,e)),
            }
        }
    }
    fn schedule(&mut self,key:Key,frame:Arc<aetherflow_headless::gpu_frame::GpuFrame>,ctx:&egui::Context) {
        if self.pending.is_some()||self.ready.as_ref().is_some_and(|r|r.key==key)||self.error.as_ref().is_some_and(|(k,_)|k==&key){return;}
        // Limit GPU dispatch/readback during active scrubbing and playback.
        if self.last_request.is_some_and(|t|t.elapsed()<Duration::from_millis(160)){
            ctx.request_repaint_after(Duration::from_millis(50));return;
        }
        let cancel=Arc::new(AtomicBool::new(false));let worker_cancel=cancel.clone();
        let settings=key.settings;let (tx,rx)=mpsc::sync_channel(1);let repaint=ctx.clone();
        let spawn=std::thread::Builder::new().name("composition-scopes".into()).spawn(move||{
            let result=gpu_scopes::compute(&frame,settings,&worker_cancel).map_err(|e|e.to_string());
            let _=tx.send(result);repaint.request_repaint();
        });
        if let Err(e)=spawn {self.error=Some((key,e.to_string()));return;}
        self.pending=Some(Pending{key,cancel,rx}); self.last_request=Some(Instant::now());
    }
}
fn density_image(data:&Data)->egui::ColorImage {
    let mode=data.settings.mode;
    let max=data.bins.iter().copied().max().unwrap_or(1).max(1) as f32;
    let intensity=|n:u32|if n==0{0}else{(48.+207.*(n as f32/max).sqrt()).round() as u8};
    let mut pixels=vec![Color32::from_rgb(12,16,19); if mode==Mode::Parade{3*SCOPE_GRID*SCOPE_GRID}else if mode==Mode::Histogram{HISTOGRAM_GRID*SCOPE_GRID}else{SCOPE_GRID*SCOPE_GRID}];
    if mode==Mode::Histogram {
        for ch in 0..4 {
            for x in 0..HISTOGRAM_GRID {
                let n=data.bins[ch*HISTOGRAM_GRID+x];if n==0{continue;}
                let height=((n as f32/max).sqrt()*((SCOPE_GRID-1) as f32)).ceil() as usize;
                for y in 0..height {
                    let i=(SCOPE_GRID-1-y)*HISTOGRAM_GRID+x;
                    let mut rgb=pixels[i].to_array();
                    match ch {0=>rgb[0]=rgb[0].max(200),1=>rgb[1]=rgb[1].max(200),2=>rgb[2]=rgb[2].max(230),_=>{rgb[0]=rgb[0].max(105);rgb[1]=rgb[1].max(105);rgb[2]=rgb[2].max(105);}}
                    pixels[i]=Color32::from_rgb(rgb[0],rgb[1],rgb[2]);
                }
            }
        }
        return egui::ColorImage::new([HISTOGRAM_GRID,SCOPE_GRID],pixels);
    }
    let channels=if mode==Mode::Parade{3}else{1};
    let width=channels*SCOPE_GRID;
    for c in 0..channels {for y in 0..SCOPE_GRID {for x in 0..SCOPE_GRID {
        let n=intensity(data.bins[c*SCOPE_GRID*SCOPE_GRID+y*SCOPE_GRID+x]);if n==0{continue;}
        let color=if mode==Mode::Parade { match c{0=>Color32::from_rgb(n,n/5,n/5),1=>Color32::from_rgb(n/5,n,n/5),_=>Color32::from_rgb(n/5,n/2,n)}}
            else if mode==Mode::Vector {Color32::from_rgb(n/2,n,n)} else {Color32::from_gray(n)};
        pixels[(SCOPE_GRID-1-y)*width+c*SCOPE_GRID+x]=color;
    }}}
    egui::ColorImage::new([width,SCOPE_GRID],pixels)
}
impl Studio {
    fn scopes_source(&self)->Option<(Key,Arc<aetherflow_headless::gpu_frame::GpuFrame>)> {
        if !self.scopes.open||!self.scopes.capture||self.gpu_device_lost.is_some(){return None;}
        let r=self.resident_preview_frame.as_ref()?;
        if r.key.layout{return None;}
        let frame=(self.session.session_id(),self.session.revision(),self.frame);
        let composition=&self.session.document().composition().id;
        if (r.key.session,r.key.revision,r.key.frame)!=frame||self.shown!=Some(frame)
            ||self.native_preview_key!=Some(frame)||self.preview_composition.as_deref()!=Some(composition.as_str())
            ||r.key.view.is_some()||self.shown_editor.is_some() {return None;}
        let scope=self.render_scope.as_ref()?;
        if scope.layout || scope.view.is_some() || (scope.session,scope.revision,scope.divisor,scope.stage,scope.adaptive_reduced)
            !=(r.key.session,r.key.revision,r.key.divisor,r.key.stage,r.key.adaptive_reduced){return None;}
        let key=Key{frame:r.key.clone(),composition:composition.clone(),settings:self.scopes.settings,
            extent:[r.frame.width(),r.frame.height()]};
        Some((key,r.frame.clone()))
    }
    pub(super) fn scopes_panel(&mut self,ui:&mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.checkbox(&mut self.scopes.capture,"Live capture").changed() && !self.scopes.capture {self.scopes.cancel();}
            egui::ComboBox::from_id_salt("scope-mode").selected_text(self.scopes.settings.mode.label()).show_ui(ui,|ui|{
                for mode in Mode::ALL {ui.selectable_value(&mut self.scopes.settings.mode,mode,mode.label());}
            });
        });
        ui.horizontal_wrapped(|ui|{
            ui.checkbox(&mut self.scopes.settings.extended,"Extended range");
            ui.checkbox(&mut self.scopes.settings.black_background,"Over black").on_hover_text("Off: straight color for nonzero alpha; zero-alpha RGB skipped. On: actual premultiplied RGB on black, including transparent black.");
        });
        ui.small("Rec.709 OETF · linear-sRGB working primaries · before viewer/output transform");
        let source=self.scopes_source();
        let current=source.as_ref().map(|(key,_)|key);
        self.scopes.poll(current,ui.ctx());
        if let Some((key,frame))=source {self.scopes.schedule(key,frame,ui.ctx());}
        if !self.scopes.capture {ui.label("Capture paused. Enable Live capture to sample the current composition.");return;}
        let Some(ready)=&self.scopes.ready else {
            if let Some((_,e))=&self.scopes.error {ui.label(format!("Scope unavailable: {e}"));}
            else if self.scopes.pending.is_some(){ui.label("Analyzing current GPU frame…");ui.ctx().request_repaint_after(Duration::from_millis(50));}
            else {ui.label("Waiting for a current authored composition frame. Cached display-only or editor-navigation images are not scope sources.");}
            // Explicit user request only: evict one display cache entry, not
            // all previews, so the normal foreground preview supplies a source.
            if ui.add_enabled(!self.playing && !self.timeline_scrub,egui::Button::new("Refresh current composition frame")).clicked() {
                self.scopes.cancel();
                self.preview_cache.remove_frame(self.frame);
                self.resident_preview_frame=None;
                self.shown=None;self.native_preview_key=None;self.requested=None;
                self.background_requested=None;self.foreground_demand=None;self.failed_preview=None;
                self.render_epochs.new_scope();self.render_scope=None;
                ui.ctx().request_repaint();
            }
            return;
        };
        let data=&ready.data;
        let range=data.settings.range();
        ui.small(format!("Frame {} · {}×{} preview · {}×{} samples",ready.key.frame.frame,data.source_extent[0],data.source_extent[1],data.sample_extent[0],data.sample_extent[1]));
        let avail=ui.available_width().max(80.);
        let height=if data.settings.mode==Mode::Vector{avail.min(300.)}else{(avail*0.52).clamp(100.,220.)};
        let (rect,_)=ui.allocate_exact_size(egui::vec2(avail,height+38.),egui::Sense::hover());
        let plot=if data.settings.mode==Mode::Vector {Rect::from_center_size(egui::pos2(rect.center().x,rect.top()+height/2.),egui::vec2(height,height))}
            else{Rect::from_min_size(rect.min+egui::vec2(38.,0.),egui::vec2((avail-38.).max(40.),height))};
        let painter=ui.painter();
        painter.image(ready.texture.id(),plot,Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.,1.)),Color32::WHITE);
        let font=egui::FontId::monospace(10.0);
        let grid=egui::Stroke::new(1.,Color32::from_rgba_unmultiplied(160,190,190,65));
        if data.settings.mode==Mode::Vector {
            painter.hline(plot.x_range(),plot.center().y,grid);painter.vline(plot.center().x,plot.y_range(),grid);
            painter.text(egui::pos2(plot.right()-3.,plot.center().y+4.),egui::Align2::RIGHT_TOP,"Cb",font.clone(),Color32::LIGHT_GRAY);
            painter.text(egui::pos2(plot.center().x+3.,plot.top()+2.),egui::Align2::LEFT_TOP,"Cr",font.clone(),Color32::LIGHT_GRAY);
            painter.text(plot.center_bottom()+egui::vec2(0.,4.),egui::Align2::CENTER_TOP,format!("Cb / Cr  {:+.2}..{:+.2}",range[0],range[1]),font.clone(),Color32::LIGHT_GRAY);
        } else if data.settings.mode==Mode::Histogram {
            painter.text(plot.left_bottom()+egui::vec2(0.,3.),egui::Align2::LEFT_TOP,format!("{:+.2}",range[0]),font.clone(),Color32::LIGHT_GRAY);
            painter.text(plot.right_bottom()+egui::vec2(0.,3.),egui::Align2::RIGHT_TOP,format!("{:+.2}",range[1]),font.clone(),Color32::LIGHT_GRAY);
            painter.text(plot.center_bottom()+egui::vec2(0.,17.),egui::Align2::CENTER_TOP,"Signal · RGB + luma (gray) · √count height",font.clone(),Color32::LIGHT_GRAY);
        } else {
            for signal in [range[0],0.,0.25,0.5,0.75,1.,range[1]] {
                if signal<range[0]||signal>range[1]{continue;}
                let y=plot.bottom()-(signal-range[0])/(range[1]-range[0])*plot.height();
                painter.hline(plot.x_range(),y,grid);
                painter.text(egui::pos2(plot.left()-3.,y),egui::Align2::RIGHT_CENTER,format!("{:.0}",signal*100.),font.clone(),Color32::LIGHT_GRAY);
            }
            if data.settings.mode==Mode::Parade {for (c,label) in ["R","G","B"].into_iter().enumerate(){
                let x=plot.left()+plot.width()*(c as f32+0.5)/3.;
                painter.text(egui::pos2(x,plot.bottom()+3.),egui::Align2::CENTER_TOP,label,font.clone(),Color32::LIGHT_GRAY);
                if c>0 {painter.vline(plot.left()+plot.width()*c as f32/3.,plot.y_range(),grid);}
            }} else {
                painter.text(plot.center_bottom()+egui::vec2(0.,3.),egui::Align2::CENTER_TOP,"Image X · signal ×100 (0–100 reference)",font.clone(),Color32::LIGHT_GRAY);
            }
        }
        painter.rect_stroke(plot,0.,egui::Stroke::new(1.,Color32::DARK_GRAY),egui::StrokeKind::Inside);
        let labels:&[&str]=match data.settings.mode{Mode::Waveform=>&["Y′"],Mode::Parade=>&["R′","G′","B′"],Mode::Vector=>&["Cb","Cr"],Mode::Histogram=>&["R′","G′","B′","Y′"]};
        ui.small(format!("{} retained color samples · {} transparent · {} invalid",data.valid,data.transparent,data.invalid));
        for (i,label) in labels.iter().enumerate(){ui.small(format!("{label}: {} below / {} above plotted range",data.below[i],data.above[i]));}
        ui.small("Outside-range samples are counted, not clipped into edge bins. Plot density uses square-root scaling.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(frame:i64)->Key{
        Key{frame:ResidentPreviewFrameKey{guide_overlay:false,session:1,revision:2,frame,divisor:1,stage:preview::AdaptiveStage::Authored,adaptive_reduced:false,layout:false,hardware:None,layout_fog:false,layout_contact:[0,10],view:None},
            composition:"comp".into(),settings:Settings::default(),extent:[128,64]}
    }
    #[test]
    fn scope_stale_pending_is_cancelled_and_not_relabelled() {
        let mut state=State::default();
        let (tx,rx)=mpsc::sync_channel(1);
        let cancellation=Arc::new(AtomicBool::new(false));
        state.pending=Some(Pending{key:key(1),cancel:cancellation.clone(),rx});
        state.reconcile(Some(&key(2)));
        assert!(cancellation.load(Ordering::Acquire));
        tx.send(Err("late".into())).unwrap();
        state.poll(Some(&key(2)),&egui::Context::default());
        assert!(state.pending.is_none());assert!(state.error.is_none());assert!(state.ready.is_none());
        state.stop();assert!(!state.capture);
    }
    #[test]
    fn scopes_panel_open_and_capture_controls_do_not_render_without_a_source() {
        let (tx, _)=mpsc::sync_channel(1);
        let (_,rx)=mpsc::sync_channel(1);
        let mut s=Studio::from_parts(tx,rx,std::env::temp_dir());
        s.sync_fields();
        let ctx=egui::Context::default();
        s.toggle_authoring_panel("scopes");
        assert!(s.scopes.open);
        let draw=|s:&mut Studio,events| {
            let mut output=ctx.run_ui(egui::RawInput{screen_rect:Some(Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(600.,480.))),events,..Default::default()},|root| {
                egui::CentralPanel::default().show(root,|ui|s.scopes_panel(ui));
            });
            output.textures_delta.clear();
            output
        };
        let _=draw(&mut s,vec![]);
        let o=draw(&mut s,vec![]);
        let pos=o.shapes.iter().find_map(|shape|match &shape.shape {
            egui::Shape::Text(t) if t.galley.text()=="Live capture"=>Some(t.pos+t.galley.size()*0.5),_=>None
        }).expect("Live capture checkbox");
        for pressed in [true,false] {let _=draw(&mut s,vec![egui::Event::PointerMoved(pos),egui::Event::PointerButton{
            pos,pressed,button:egui::PointerButton::Primary,modifiers:egui::Modifiers::NONE
        }]);}
        assert!(s.scopes.capture);assert!(s.scopes.pending.is_none(),"never render to fabricate a scope");
        s.toggle_authoring_panel("scopes");assert!(!s.scopes.open);assert!(!s.scopes.capture);
    }
}
