//! Separate editor-only wireframe geometry overlay. Never an authored scene
//! render, accepted preview, material/lighting contribution or export input.
use super::*;
use std::sync::atomic::{AtomicBool,Ordering};
#[derive(Clone,Debug,PartialEq)]
struct Key{
    session:u64,revision:u64,frame:i64,composition:String,
    camera:Option<aetherflow_headless::editor_camera::Navigation>,
    layout:bool,hardware:Option<bool>,extent:[u32;2],
    source_stamp:u64,registry:Option<u64>,
}
struct Job{
    key:Key,cancel:Arc<AtomicBool>,
    rx:mpsc::Receiver<Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,String>>,
}
#[derive(Default)]
pub(super) struct State{
    job:Option<Job>,ready:Option<(Key,NativePreviewTexture)>,failed:Option<(Key,String)>,
    source_stamp:Option<(u64,u64,Instant,u64)>,
}
impl State{
    pub(super) fn reset(&mut self)->Option<NativePreviewTexture>{
        self.cancel();
        self.failed=None;self.source_stamp=None;
        self.ready.take().map(|(_,t)|t)
    }
    pub(super) fn cancel(&mut self){
        if let Some(job)=self.job.as_ref(){job.cancel.store(true,Ordering::Release);}
    }
    pub(super) fn refresh_sources(&mut self){self.source_stamp=None;self.failed=None;}
    fn stamp(&mut self,doc:&Document,session:u64,revision:u64)->u64{
        use std::hash::{Hash,Hasher};
        if let Some((s,r,last,stamp))=self.source_stamp{if s==session&&r==revision&&last.elapsed()<Duration::from_millis(500){return stamp;}}
        // Same conservative file identity as native media preview cache.
        // This is editor display reuse, never a cryptographic render witness.
        let mut hash=std::collections::hash_map::DefaultHasher::new();
        for asset in doc.assets.iter().filter(|a|a.path.is_some()){
            asset.id.hash(&mut hash);
            if let Some(path)=&asset.path{
                aetherflow_headless::media::gpu_source_cache_key(std::path::Path::new(path)).unwrap_or_else(|e|e.to_string()).hash(&mut hash);
            }
        }
        let value=hash.finish();self.source_stamp=Some((session,revision,Instant::now(),value));value
    }
}
impl Studio{
    pub(super) fn reconcile_wireframe_overlay(&mut self){
        // No idle document walk or file IO when wireframe is off.
        if !self.viewport_wireframe||self.region_viewer.active||self.alpha.item_view||self.composition_tab_suspended()
            ||self.gpu_device_lost.is_some()||self.gizmo_active()||self.authoring.views.editor.drag.is_some()
            ||(self.wireframe_overlay.job.is_some()&&self.smart_viewer_is_node())
            ||self.authoring.views.full_view.is_some_and(|v|self.authoring.views.enabled&&v!=0)
            ||self.ux.maximized_panel.as_ref().is_some_and(|n|n!="Composition")
        { self.wireframe_overlay.cancel(); }
        let current=(self.session.session_id(),self.session.revision(),self.frame);
        if self.wireframe_overlay.job.as_ref().is_some_and(|job|(job.key.session,job.key.revision,job.key.frame)!=current){self.wireframe_overlay.cancel();}
        if self.wireframe_overlay.ready.as_ref().is_some_and(|(k,_)|(k.session,k.revision,k.frame)!=current){
            let old=self.wireframe_overlay.ready.take().map(|(_,t)|t);self.release_native_preview(old);
        }
    }
    /// Camera/perspective rendered pane only. Orthographic guides remain
    /// independent; region ROI does not silently composite a whole overlay.
    pub(super) fn paint_wireframe_overlay(&mut self,ui:&egui::Ui,doc:&Document,image:Rect,clip:Rect){
        if !self.viewport_wireframe||self.region_viewer.active||self.gizmo_active()||self.authoring.views.editor.drag.is_some()||self.timeline_scrub||self.playing
            ||self.gpu_device_lost.is_some()||self.gpu_render_state.is_none()
            ||!image.intersect(clip).is_positive(){
            if self.viewport_wireframe{self.wireframe_overlay.cancel();}
            return;
        }
        if !self.viewport_wireframe_for_document(doc){self.wireframe_overlay.cancel();return;}
        let [cw,ch]=[doc.composition().width,doc.composition().height];
        // Overlay has its own physical display resolution independent of
        // beauty's adaptive render divisor, fixed Full/Half/Quarter or cache.
        let fit=(image.width()*ui.ctx().pixels_per_point()/cw as f32)
            .min(image.height()*ui.ctx().pixels_per_point()/ch as f32).min(1.);
        let cap=(4_194_304_f32/(cw as f32*ch as f32)).sqrt().min(4096./cw as f32).min(4096./ch as f32);
        let factor=fit.min(cap).max(0.);
        let extent=[((cw as f32*factor).floor() as u32).max(1),((ch as f32*factor).floor() as u32).max(1)];
        let(session,revision)=(self.session.session_id(),self.session.revision());
        let key=Key{session,revision,frame:self.frame,composition:doc.composition().id.clone(),camera:self.editor_view(),
            layout:self.viewport_layout_for_document(doc),hardware:self.viewport_hardware_for_document(doc).then_some(self.viewport_hardware_fog),extent,
            source_stamp:self.wireframe_overlay.stamp(doc,session,revision),
            registry:aetherflow_headless::plugin_api::external_effect_generation()};
        if self.wireframe_overlay.job.as_ref().is_some_and(|job|job.key!=key){self.wireframe_overlay.cancel();}
        if self.wireframe_overlay.ready.as_ref().is_some_and(|(k,_)|k!=&key){
            let old=self.wireframe_overlay.ready.take().map(|(_,t)|t);self.release_native_preview(old);
        }
        if self.wireframe_overlay.failed.as_ref().is_some_and(|(k,_)|k!=&key){self.wireframe_overlay.failed=None;}
        let ready=self.wireframe_overlay.job.as_ref().and_then(|job|match job.rx.try_recv(){
            Ok(result)=>Some(result),Err(mpsc::TryRecvError::Disconnected)=>Some(Err("Wireframe worker disconnected".into())),Err(_)=>None,
        });
        if let Some(result)=ready{
            let job=self.wireframe_overlay.job.take().unwrap();
            if job.key==key&&!job.cancel.load(Ordering::Acquire){
                match result{
                    Ok(output)=>{
                        if let Some(state)=self.gpu_render_state.as_ref(){
                            let id=state.renderer.write().register_native_texture(&state.device,output.view(),eframe::wgpu::FilterMode::Linear);
                            let old=self.wireframe_overlay.ready.replace((key.clone(),NativePreviewTexture{id,output})).map(|(_,t)|t);
                            self.release_native_preview(old);
                            self.status="Wireframe · native geometry depth (not material/fog/alpha compositing)".into();
                        }
                    }
                    Err(e)=>{self.status=format!("Wireframe unavailable · {e}");self.wireframe_overlay.failed=Some((key.clone(),e));}
                }
            }
        }
        if let Some((_,texture))=self.wireframe_overlay.ready.as_ref().filter(|(k,_)|k==&key){
            ui.painter().with_clip_rect(clip.intersect(ui.clip_rect())).image(texture.id,image,Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.,1.)),Color32::WHITE);
            return;
        }
        if self.wireframe_overlay.job.is_none()&&self.wireframe_overlay.failed.is_none(){
            match self.preview_camera_document(doc){
                Ok(mut work)=>{
                    if key.layout{aetherflow_headless::scene_render_settings::request_layout_viewport(&mut work);}
                    else if let Some(fog)=key.hardware{aetherflow_headless::scene_render_settings::request_hardware_viewport(&mut work,fog);}
                    let time=self.time();let (tx,rx)=mpsc::sync_channel(1);let cancel=Arc::new(AtomicBool::new(false));let worker_cancel=cancel.clone();
                    let permits=self.render_epochs.clone();let ctx=ui.ctx().clone();
                    let spawn=std::thread::Builder::new().name("viewport-wireframe-geometry-only".into()).spawn(move||{
                        let cancelled=||worker_cancel.load(Ordering::Acquire);
                        let result=if let Some(_permit)=permits.acquire_preview_job(cancelled){
                            aetherflow_headless::gpu_display::prepare_wireframe_overlay_cancelable(&work,time,extent,&cancelled)
                                .map(Arc::new).map_err(|e|e.to_string())
                        }else{Err("Wireframe overlay superseded".into())};
                        let _=tx.send(result);ctx.request_repaint();
                    });
                    match spawn{
                        Ok(_)=>{self.wireframe_overlay.job=Some(Job{key,cancel,rx});self.status="Preparing independent wireframe overlay".into();}
                        Err(e)=>{self.status=format!("Wireframe unavailable · {e}");self.wireframe_overlay.failed=Some((key,e.to_string()));}
                    }
                }
                Err(e)=>{self.status=format!("Wireframe unavailable · {e}");self.wireframe_overlay.failed=Some((key,e.to_string()));}
            }
        }
    }
}
