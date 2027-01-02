use super::*;
use std::path::Path;
type PreviewKey = (u64, u64, String);
type PreviewResult = (
    PreviewKey,
    Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String>,
    Option<f64>,
);

fn render_preview_gpu(
    document: &Document,
    size: [u32; 2],
    cancel: &std::sync::atomic::AtomicBool,
    composition_thumbnail:bool,
) -> Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String> {
    let time = evaluate::frame_time(document.composition(), 0).map_err(|e| e.to_string())?;
    let cancelled = || cancel.load(std::sync::atomic::Ordering::Acquire);
    // A tiny Project composition thumbnail is auxiliary draft artwork,
    // not a Final/export or commit witness. Use the existing explicit
    // Quarter review path; its own supported-scene/fallback rules remain.
    let frame = if composition_thumbnail {
        render::at_time_gpu_fast_review_cancelable(document,time,4,&cancelled).map(|(frame,_)|frame)
    } else {render::at_time_gpu_auxiliary_preview_cancelable(document, time, &cancelled)}
        .map_err(|error| error.to_string())?;
    aetherflow_headless::gpu_display::prepare_canvas_sized(&frame, size[0], size[1], &cancelled)
        .map(Arc::new)
        .map_err(|error| error.to_string())
}
#[derive(Default)]
pub(super) struct State {
    pending: Option<(
        PreviewKey,
        mpsc::Receiver<PreviewResult>,
        Arc<std::sync::atomic::AtomicBool>,
    )>,
    key: Option<PreviewKey>,
    texture: Option<egui::TextureId>,
    fps: Option<f64>,
    error: Option<String>,
    wanted:Option<(PreviewKey,Instant)>,
    painted:bool,
}
impl State {
    fn cancel_inflight(&mut self) {
        // Retain the receiver until real work returns: selection changes,
        // visibility changes and busy Viewer work cannot spawn a duplicate.
        if let Some((_,_,cancel))=self.pending.as_ref(){cancel.store(true,std::sync::atomic::Ordering::Release);}
    }
    pub(super) fn begin_paint(&mut self){self.painted=false;}
    pub(super) fn end_paint(&mut self){if !self.painted{self.cancel_inflight();self.wanted=None;}}
    fn demand(&mut self,key:&PreviewKey,idle:bool,now:Instant)->bool{
        if !idle{self.cancel_inflight();self.wanted=None;return false;}
        if self.wanted.as_ref().is_none_or(|(old,_)|old!=key){self.wanted=Some((key.clone(),now));}
        self.wanted.as_ref().is_some_and(|(_,start)|now.saturating_duration_since(*start)>=Duration::from_millis(350))
    }
    pub(super) fn cancel_pending(&mut self) {
        self.cancel_inflight();
        self.wanted=None;
        self.key = None;
        self.texture = None;
        self.fps = None;
        self.error = None;
    }
}
impl Studio {
    fn project_resident_thumbnail(&self,key:&PreviewKey)->Option<(egui::TextureId,egui::Vec2)>{
        if self.preview_composition.as_deref()!=Some(key.2.as_str())
            || self.session.document().composition().id!=key.2
            || self.shown!=Some((key.0,key.1,0))
            || self.native_preview_key!=self.shown{return None;}
        let r=self.resident_preview_frame.as_ref()?;
        if (r.key.session,r.key.revision,r.key.frame)!=(key.0,key.1,0)
            ||r.key.guide_overlay||r.key.layout||r.key.view.is_some()||r.accepted.is_some(){return None;}
        let display=self.native_preview.as_ref()?;
        Some((display.id,egui::vec2(display.output.width() as f32,display.output.height() as f32)))
    }
    pub(super) fn project_preview_header(&mut self, ui: &mut egui::Ui, doc: &Document) {
        self.project_preview.painted=ui.is_rect_visible(Rect::from_min_size(
            ui.cursor().min,egui::vec2(ui.available_width().max(96.),64.)));
        let id = self.project_selection.clone();
        let asset = doc.assets.iter().find(|a| a.id == id);
        let comp = doc.compositions.iter().find(|c| c.id == id);
        let Some(name) = asset
            .map(|a| a.name.as_str())
            .or_else(|| comp.map(|c| c.name.as_str()))
        else {
            self.project_preview.cancel_inflight();self.project_preview.wanted=None;
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(96., 64.), egui::Sense::hover());
                ui.painter()
                    .rect_filled(rect, 3., Color32::from_rgb(18, 21, 27));
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "◇",
                    egui::FontId::proportional(25.),
                    Color32::GRAY,
                );
                ui.vertical(|ui| {
                    ui.weak("No item selected");
                    ui.small("Select an item to preview");
                });
            });
            ui.separator();
            return;
        };
        let key = (self.session.session_id(), self.session.revision(), id.clone());
        if self
            .project_preview
            .pending
            .as_ref()
            .is_some_and(|(pending_key, _, _)| pending_key != &key)
        {
            self.project_preview.cancel_inflight();
        }
        let current_document=std::ptr::eq(doc,self.session.document());
        let resident=comp.filter(|_|current_document).and_then(|_|self.project_resident_thumbnail(&key));
        let idle=current_document&&self.project_preview.painted&&!self.playing&&!self.timeline_scrub&&self.requested.is_none()&&self.background_requested.is_none()
            &&self.export_job.is_none()&&!aetherflow_headless::native_render_admission::assistant_preview_pending()
            &&!ui.input(|i|i.pointer.primary_down());
        let ready_to_start=self.project_preview.demand(&key,idle&&resident.is_none(),Instant::now());
        let mut completed = None;
        if let Some((_, rx, cancel)) = &self.project_preview.pending {
            match rx.try_recv() {
                Ok(result) => completed = Some((result,cancel.load(std::sync::atomic::Ordering::Acquire))),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.project_preview.pending = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(40))
                }
            }
        }
        if let Some(((k, result, fps),cancelled)) = completed {
            self.project_preview.pending = None;
            if !cancelled&&k == key && self.gpu_device_lost.is_none() {
                self.project_preview.key = Some(k);
                self.project_preview.fps = fps;
                self.project_preview.texture = None;
                self.project_preview.error = None;
                match result {
                    Ok(image) => match self.present_project_preview_gpu(image) {
                        Ok(texture) => self.project_preview.texture = Some(texture),
                        Err(error) => self.project_preview.error = Some(error),
                    },
                    Err(e) => self.project_preview.error = Some(e),
                }
            }
        }
        if self.gpu_device_lost.is_none()
            && self.project_preview.key.as_ref() != Some(&key)
            && self.project_preview.pending.is_none()
            && ready_to_start
        {
            let (tx, rx) = mpsc::sync_channel(1);
            let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
            self.project_preview.pending = Some((key.clone(), rx, cancel.clone()));
            let d = self.session.shared_document();
            let k = key.clone();
            let is_composition=comp.is_some();
            let ctx = ui.ctx().clone();
            let cancel = cancel.clone();
            std::thread::spawn(move || {
                let asset = d.assets.iter().find(|a| a.id == k.2);
                let fps = asset
                    .filter(|a| a.kind == "video")
                    .and_then(|a| a.path.as_ref())
                    .and_then(|path| {
                        aetherflow_headless::media::run_helper(&["probe".into(), path.clone()])
                            .ok()
                            .and_then(|v| serde_json::from_slice::<serde_json::Value>(&v).ok())
                            .and_then(|v| v["fps"].as_f64())
                            .filter(|v| v.is_finite() && *v > 0.)
                    });
                let result = (|| -> Result<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>, String> {
                    if asset.is_some_and(|a| a.kind == "audio" || a.kind == "null") {
                        return Err("No visual preview for this item".into());
                    }
                    let d = if d.compositions.iter().any(|c| c.id == k.2) {
                        let mut d = d.as_ref().clone();
                        d.active_composition = Some(k.2.clone());
                        d
                    } else {
                        editor::composition_from_item(&d, &k.2)
                            .map_err(|e| e.to_string())?
                            .0
                    };
                    let c = d.composition();
                    let scale = (96. / c.width as f64).min(64. / c.height as f64);
                    let size = [
                        (c.width as f64 * scale).round().max(1.) as u32,
                        (c.height as f64 * scale).round().max(1.) as u32,
                    ];
                    render_preview_gpu(&d, size, &cancel,is_composition)
                })();
                let _ = tx.send((k, result, fps));
                ctx.request_repaint();
            });
        }
        if resident.is_none()&&idle&&self.project_preview.key.as_ref()!=Some(&key)
            &&self.project_preview.pending.is_none()&&!ready_to_start{
            ui.ctx().request_repaint_after(Duration::from_millis(350));
        }
        ui.horizontal(|ui| {
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(96., 64.), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, 3., Color32::from_rgb(18, 21, 27));
            if let Some((id,size))=resident{
                let scale=(rect.width()/size.x).min(rect.height()/size.y);
                ui.painter().image(id,Rect::from_center_size(rect.center(),size*scale),
                    Rect::from_min_max(egui::Pos2::ZERO,egui::pos2(1.,1.)),Color32::WHITE);
            }else if self.project_preview.key.as_ref() == Some(&key) {
                if let Some(t) = &self.project_preview.texture {
                    let texture_size = self
                        .native_project_preview
                        .as_ref()
                        .map(|preview| {
                            egui::vec2(
                                preview.output.width() as f32,
                                preview.output.height() as f32,
                            )
                        })
                        .unwrap_or(egui::Vec2::ONE);
                    let scale = (rect.width() / texture_size.x).min(rect.height() / texture_size.y);
                    ui.painter().image(
                        *t,
                        Rect::from_center_size(rect.center(), texture_size * scale),
                        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        Color32::WHITE,
                    );
                } else {
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "◇",
                        egui::FontId::proportional(25.),
                        Color32::GRAY,
                    );
                }
            }
            if response
                .on_hover_text(
                    self.project_preview
                        .error
                        .as_deref()
                        .unwrap_or(if comp.is_some(){"Composition draft thumbnail · Open in Item Viewer"}else{"Open in Item Viewer"}),
                )
                .clicked()
            {
                self.alpha.item_layer = None;
                self.alpha.item_view = true;
                self.alpha.item_frame = 0;
            }
            ui.vertical(|ui| {
                ui.add(egui::Label::new(egui::RichText::new(name).strong()).truncate());
                if let Some(c) = comp {
                    ui.small(format!("Composition · {} × {}", c.width, c.height));
                    ui.small(format!(
                        "{:.3} fps · {:.3} s",
                        c.fps.num as f64 / c.fps.den as f64,
                        c.duration.num as f64 / c.duration.den as f64
                    ));
                    ui.small(&c.working_space);
                } else if let Some(a) = asset {
                    ui.small(format!("{} · {} × {}", a.kind, a.size[0], a.size[1]));
                    let fps = if self.project_preview.key.as_ref() == Some(&key) {
                        self.project_preview.fps
                    } else {
                        None
                    };
                    ui.small(format!(
                        "{} · {}",
                        fps.map(|f| format!("{f:.3} fps (nominal)"))
                            .unwrap_or_else(|| "fps —".into()),
                        a.duration
                            .map(|d| format!("{d:.3} s"))
                            .unwrap_or_else(|| "Still / untimed".into())
                    ));
                    ui.small(
                        a.path
                            .as_ref()
                            .and_then(|p| Path::new(p).extension())
                            .and_then(|e| e.to_str())
                            .map(str::to_uppercase)
                            .unwrap_or_else(|| "Native".into()),
                    );
                }
            });
        });
        ui.separator();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnail_demand_waits_for_idle_and_cancels_hidden_stale_worker(){
        let mut state=State::default();
        let key=(1,2,"comp".into());let now=Instant::now();
        assert!(!state.demand(&key,true,now));
        assert!(!state.demand(&key,true,now+Duration::from_millis(349)));
        assert!(state.demand(&key,true,now+Duration::from_millis(350)));
        let(_tx,rx)=mpsc::sync_channel(1);
        let cancel=Arc::new(std::sync::atomic::AtomicBool::new(false));
        state.pending=Some((key.clone(),rx,cancel.clone()));
        assert!(!state.demand(&key,false,now+Duration::from_secs(1)));
        assert!(cancel.load(std::sync::atomic::Ordering::Acquire));
        assert!(state.pending.is_some(),"do not start duplicate worker while old work drains");
        let fresh=Arc::new(std::sync::atomic::AtomicBool::new(false));
        let(_tx,rx)=mpsc::sync_channel(1);state.pending=Some((key,rx,fresh.clone()));
        state.begin_paint();state.end_paint();
        assert!(fresh.load(std::sync::atomic::Ordering::Acquire));
        assert!(state.wanted.is_none());
    }

    #[test]
    #[ignore = "requires native GPU; verifies the project-item preview render boundary"]
    fn project_item_preview_uses_gpu_without_cpu_pixel_paths() {
        let document = editor::blank();
        let cancel = std::sync::atomic::AtomicBool::new(false);
        render::reset_cpu_pixel_path_counters();
        let output = render_preview_gpu(&document, [64, 36], &cancel,false).unwrap();
        assert_eq!([output.width(), output.height()], [64, 36]);
        let counters = render::cpu_pixel_path_counters();
        assert_eq!(counters.reference_render_calls, 0);
        assert_eq!(counters.precision_image_calls, 0);
        assert_eq!(counters.rgba8_pack_calls, 0);
        assert_eq!(counters.image_export_calls, 0);
    }
}
