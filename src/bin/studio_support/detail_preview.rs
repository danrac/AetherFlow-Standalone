use super::*;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub origin: [f64; 2],
    pub scale: f64,
    pub size: [u32; 2],
}
type Key = (u64, u64, i64);
type DetailResult = (Key, View, Result<egui::ColorImage, String>);
#[derive(Default)]
pub struct State {
    pending: Option<mpsc::Receiver<DetailResult>>,
    shown: Option<(Key, View, egui::TextureHandle)>,
    failed: Option<(Key, View)>,
}
impl Studio {
    pub(super) fn detail_preview(
        &mut self,
        ui: &mut egui::Ui,
        _doc: &Document,
        origin: egui::Pos2,
        scale: f32,
        canvas: Rect,
    ) {
        let snapshot = self.session.snapshot();
        let doc = &snapshot.document;
        if scale <= 0.
            || !canvas.is_positive()
            || doc
                .composition()
                .layers
                .iter()
                .any(|l| l.scene_3d || l.effects.iter().any(aetherflow_headless::effects::spatial))
        {
            return;
        }
        let density = (scale * ui.ctx().pixels_per_point()) as f64;
        if density <= 1. {
            return;
        }
        let key = (snapshot.session_id, snapshot.revision, self.frame);
        let view = View {
            origin: [
                ((canvas.left() - origin.x) / scale) as f64,
                ((canvas.top() - origin.y) / scale) as f64,
            ],
            scale: density,
            size: [
                (canvas.width() * ui.ctx().pixels_per_point())
                    .ceil()
                    .clamp(1., 4096.) as u32,
                (canvas.height() * ui.ctx().pixels_per_point())
                    .ceil()
                    .clamp(1., 4096.) as u32,
            ],
        };
        if let Some(rx) = &self.detail.pending {
            match rx.try_recv() {
                Ok((k, v, result)) => {
                    self.detail.pending = None;
                    if k == key && v == view {
                        match result {
                            Ok(image) => {
                                self.detail.shown = Some((
                                    k,
                                    v,
                                    ui.ctx().load_texture(
                                        "detail-preview",
                                        image,
                                        egui::TextureOptions::LINEAR,
                                    ),
                                ))
                            }
                            Err(e) => {
                                self.detail.failed = Some((k, v));
                                self.status = e;
                            }
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.detail.pending = None,
                Err(_) => (),
            }
        }
        if let Some((k, v, texture)) = &self.detail.shown {
            if *k == key {
                let min = origin + egui::vec2(v.origin[0] as f32, v.origin[1] as f32) * scale;
                let size =
                    egui::vec2(v.size[0] as f32, v.size[1] as f32) * (scale / v.scale as f32);
                ui.painter().with_clip_rect(canvas).image(
                    texture.id(),
                    Rect::from_min_size(min, size),
                    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
        }
        let ready = self
            .detail
            .shown
            .as_ref()
            .is_some_and(|(k, v, _)| *k == key && *v == view);
        if !ready && self.detail.pending.is_none() && self.detail.failed != Some((key, view)) {
            let (tx, rx) = mpsc::sync_channel(1);
            self.detail.pending = Some(rx);
            let d = doc.clone();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let result = (|| {
                    let t =
                        evaluate::frame_time(d.composition(), key.2).map_err(|e| e.to_string())?;
                    let mut image = render::viewport(&d, t, view.origin, view.scale, view.size)
                        .map_err(|e| e.to_string())?;
                    let bg = project_properties::background(&d)
                        .map(|rgb| rgb.map(|v| linear(v as f64 / 255.) as f32));
                    for (i, p) in image.pixels.iter_mut().enumerate() {
                        let x = view.origin[0] + (i as u32 % image.width) as f64 / view.scale;
                        let y = view.origin[1] + (i as u32 / image.width) as f64 / view.scale;
                        let gray = if ((x / 16.).floor() as i64 + (y / 16.).floor() as i64) % 2 == 0
                        {
                            0.12
                        } else {
                            0.18
                        };
                        let alpha = p[3];
                        for (i, v) in p[..3].iter_mut().enumerate() {
                            *v += bg.map_or(gray, |c| c[i]) * (1. - alpha);
                        }
                        p[3] = 1.;
                    }
                    Ok(egui::ColorImage::from_rgba_unmultiplied(
                        [image.width as usize, image.height as usize],
                        &render::rgba8(&image),
                    ))
                })();
                let _ = tx.send((key, view, result));
                ctx.request_repaint();
            });
        }
        if self.detail.pending.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }
    }
}
