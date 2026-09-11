use super::*;
use std::collections::VecDeque;
pub const BUDGET: usize = 128 * 1024 * 1024;
#[derive(Default)]
pub struct Cache {
    pub scope: Option<(u64, u64)>,
    pub generation: u64,
    pub frames: VecDeque<(i64, egui::TextureHandle, usize)>,
    pub bytes: usize,
    pub warming: bool,
}
impl Cache {
    pub fn reset_scope(&mut self, scope: (u64, u64)) {
        if self.scope != Some(scope) {
            self.scope = Some(scope);
            self.frames.clear();
            self.bytes = 0;
            self.warming = true;
        }
    }
    pub fn purge(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.scope = None;
        self.frames.clear();
        self.bytes = 0;
        self.warming = true;
    }
    pub fn get(&self, frame: i64) -> Option<egui::TextureHandle> {
        self.frames
            .iter()
            .find(|(id, _, _)| *id == frame)
            .map(|(_, texture, _)| texture.clone())
    }
    pub fn insert(&mut self, frame: i64, texture: egui::TextureHandle) {
        let bytes = texture.size()[0] * texture.size()[1] * 4;
        if bytes > BUDGET {
            return;
        }
        if let Some(index) = self.frames.iter().position(|(id, _, _)| *id == frame) {
            let (_, _, old) = self.frames.remove(index).unwrap();
            self.bytes -= old;
        }
        while self.bytes + bytes > BUDGET || self.frames.len() >= 120 {
            if let Some((_, _, old)) = self.frames.pop_front() {
                self.bytes -= old;
            } else {
                break;
            }
        }
        self.bytes += bytes;
        self.frames.push_back((frame, texture, bytes));
    }
}
pub fn scale_corner(
    layer: &Layer,
    time: Time,
    corner: [f64; 2],
    size: [f64; 2],
    point: [f64; 2],
    uniform: bool,
) -> ([f64; 2], [f64; 2]) {
    let (p, _) = evaluate::layer_values(layer, time).unwrap();
    let tr = evaluate::transform(layer, time).unwrap();
    let opposite = [size[0] - corner[0], size[1] - corner[1]];
    let fixed = evaluate::world(opposite, p, &tr);
    let (sin, cos) = tr.rotation.to_radians().sin_cos();
    let delta = [point[0] - fixed[0], point[1] - fixed[1]];
    let mut scale = [
        ((cos * delta[0] + sin * delta[1]) / (corner[0] - opposite[0])).clamp(0.000001, 1000.),
        ((-sin * delta[0] + cos * delta[1]) / (corner[1] - opposite[1])).clamp(0.000001, 1000.),
    ];
    if uniform {
        let ratio = if (scale[0] / tr.scale[0] - 1.).abs() > (scale[1] / tr.scale[1] - 1.).abs() {
            scale[0] / tr.scale[0]
        } else {
            scale[1] / tr.scale[1]
        };
        scale = [
            (tr.scale[0] * ratio).clamp(0.000001, 1000.),
            (tr.scale[1] * ratio).clamp(0.000001, 1000.),
        ];
    }
    let v = [
        (opposite[0] - tr.anchor[0]) * scale[0],
        (opposite[1] - tr.anchor[1]) * scale[1],
    ];
    (
        [
            fixed[0] - cos * v[0] + sin * v[1],
            fixed[1] - sin * v[0] - cos * v[1],
        ],
        scale,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn purge_rejects_inflight_pre_purge_frames_and_restarts_automatic_cache() {
        let (tx, _) = mpsc::sync_channel(1);
        let (results, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let snap = s.session.snapshot();
        s.preview_cache.purge();
        results
            .send(RenderResult {
                generation: 0,
                session: snap.session_id,
                revision: snap.revision,
                frame: 0,
                started: Instant::now(),
                result: Ok((
                    egui::ColorImage::new([1, 1], vec![Color32::WHITE]),
                    "test".into(),
                )),
            })
            .unwrap();
        let ctx = egui::Context::default();
        s.request_render(&ctx);
        assert!(s.texture.is_none());
        assert!(s.preview_cache.frames.is_empty());
        assert!(s.preview_cache.warming);
        assert_eq!(s.stale_count, 1);
    }
    #[test]
    fn scaling_preserves_opposite_corner_and_uniform_ratio() {
        let doc = editor::demo();
        let layer = &doc.composition().layers[1];
        let mut layer = layer.clone();
        layer.tracks.clear();
        layer.transform.rotation = 31.;
        layer.transform.anchor = [20., 17.];
        layer.transform.scale = [1.5, 0.8];
        let time = Time::new(0, 1).unwrap();
        let size = layer.size;
        let (p, _) = evaluate::layer_values(&layer, time).unwrap();
        let old = evaluate::transform(&layer, time).unwrap();
        let fixed = evaluate::world([0., 0.], p, &old);
        let desired = evaluate::world([size[0] * 1.4, size[1] * 1.8], p, &old);
        let (position, scale) = scale_corner(&layer, time, size, size, desired, true);
        let mut new = old.clone();
        new.scale = scale;
        let actual = evaluate::world([0., 0.], position, &new);
        assert!((actual[0] - fixed[0]).abs() < 1e-8);
        assert!((actual[1] - fixed[1]).abs() < 1e-8);
        assert!((scale[0] / old.scale[0] - scale[1] / old.scale[1]).abs() < 1e-8);
    }
    #[test]
    fn preview_cache_evicts_and_invalidates_on_revision_change() {
        let ctx = egui::Context::default();
        let mut cache = Cache::default();
        cache.reset_scope((1, 1));
        let mut output = ctx.run_ui(Default::default(), |ui| {
            for frame in 0..125 {
                let image = egui::ColorImage::new([1, 1], vec![Color32::WHITE]);
                cache.insert(
                    frame,
                    ui.ctx()
                        .load_texture(format!("test-{frame}"), image, Default::default()),
                );
            }
        });
        output.textures_delta.clear();
        assert_eq!(cache.frames.len(), 120);
        assert!(cache.get(0).is_none());
        assert!(cache.get(124).is_some());
        cache.reset_scope((1, 2));
        assert_eq!(cache.bytes, 0);
        assert!(cache.frames.is_empty());
    }
}
