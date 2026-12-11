use super::*;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
pub const MAX_FRAMES: usize = 10_000;
pub const DEFAULT_MIB: usize = 2048;

/// Pick the smallest display texture that still supplies one preview sample
/// per physical viewer pixel. Composition rendering remains at `frame_extent`;
/// this only sizes the final display/conversion pass.
pub fn display_extent(
    frame_extent: [u32; 2],
    composition_extent: [u32; 2],
    viewport_points: [f32; 2],
    zoom: f32,
    pixels_per_point: f32,
    divisor: u32,
) -> [u32; 2] {
    if frame_extent.contains(&0)
        || composition_extent.contains(&0)
        || viewport_points
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
        || !zoom.is_finite()
        || zoom <= 0.0
        || !pixels_per_point.is_finite()
        || pixels_per_point <= 0.0
    {
        return frame_extent;
    }
    let fit = (viewport_points[0] / composition_extent[0] as f32)
        .min(viewport_points[1] / composition_extent[1] as f32)
        .min(1.5)
        * zoom;
    let physical_per_frame_sample = fit * pixels_per_point * divisor.max(1) as f32;
    let ratio = physical_per_frame_sample.clamp(0.0, 1.0);
    [
        ((frame_extent[0] as f32 * ratio).ceil() as u32).clamp(1, frame_extent[0]),
        ((frame_extent[1] as f32 * ratio).ceil() as u32).clamp(1, frame_extent[1]),
    ]
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CacheIntent {
    #[default]
    Idle,
    SpaceFillAndPlay {
        first: i64,
        last: i64,
    },
    RamFillAndPlay {
        first: i64,
        last: i64,
    },
    RamPlayCached {
        first: i64,
        last: i64,
    },
}
#[derive(Default)]
pub struct Cache {
    pub scope: Option<(u64, u64)>,
    pub generation: u64,
    pub frames: VecDeque<(i64, egui::TextureHandle, usize)>,
    // Timeline scrubbing asks about the same frames repeatedly. Keep membership
    // and texture lookup independent of the number of frames already cached.
    by_frame: HashMap<i64, (egui::TextureHandle, usize)>,
    gpu_frames: VecDeque<(
        i64,
        Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
        usize,
    )>,
    gpu_by_frame: HashMap<
        i64,
        (
            Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
            usize,
        ),
    >,
    pub bytes: usize,
    pub budget: usize,
    pub warming: bool,
}
impl Cache {
    pub fn set_budget(&mut self, mib: usize) {
        let next = mib.clamp(256, 8192) * 1024 * 1024;
        if next > self.budget {
            self.warming = true;
        }
        self.budget = next;
        while self.bytes > self.budget {
            if !self.evict_oldest() {
                break;
            }
        }
    }
    pub fn reset_scope(&mut self, scope: (u64, u64)) {
        if self.scope != Some(scope) {
            self.scope = Some(scope);
            self.frames.clear();
            self.by_frame.clear();
            self.gpu_frames.clear();
            self.gpu_by_frame.clear();
            self.bytes = 0;
            self.warming = true;
        }
    }
    pub fn purge(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.scope = None;
        self.frames.clear();
        self.by_frame.clear();
        self.gpu_frames.clear();
        self.gpu_by_frame.clear();
        self.bytes = 0;
        self.warming = true;
    }
    pub fn get(&self, frame: i64) -> Option<egui::TextureHandle> {
        self.by_frame
            .get(&frame)
            .map(|(texture, _)| texture.clone())
    }
    pub fn get_gpu(
        &self,
        frame: i64,
    ) -> Option<Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>> {
        self.gpu_by_frame
            .get(&frame)
            .map(|(texture, _)| texture.clone())
    }
    pub fn contains(&self, frame: i64) -> bool {
        self.by_frame.contains_key(&frame) || self.gpu_by_frame.contains_key(&frame)
    }
    pub fn cached_frames(&self) -> Vec<i64> {
        let mut frames: Vec<_> = self
            .by_frame
            .keys()
            .chain(self.gpu_by_frame.keys())
            .copied()
            .collect();
        frames.sort_unstable();
        frames.dedup();
        frames
    }
    pub(super) fn cached_count_in_range(&self, first: i64, last: i64) -> usize {
        self.cached_frames()
            .into_iter()
            .filter(|frame| first <= *frame && *frame <= last)
            .count()
    }
    pub fn contains_range(&self, first: i64, last: i64) -> bool {
        first <= last && (first..=last).all(|frame| self.contains(frame))
    }
    pub fn first_missing(&self, first: i64, last: i64, start: i64) -> Option<i64> {
        if first > last {
            return None;
        }
        let start = start.clamp(first, last);
        (start..=last)
            .chain(first..start)
            .find(|frame| !self.contains(*frame))
    }
    /// Return the cached span containing `preferred`; when that frame is not
    /// cached, choose the longest available span (earliest wins ties).
    pub fn contiguous_span(&self, first: i64, last: i64, preferred: i64) -> Option<(i64, i64)> {
        let ranges = cached_ranges(
            self.by_frame
                .keys()
                .chain(self.gpu_by_frame.keys())
                .copied(),
            first,
            last,
        );
        ranges
            .iter()
            .copied()
            .find(|(start, end)| *start <= preferred && preferred <= *end)
            .or_else(|| {
                ranges
                    .into_iter()
                    .max_by_key(|(start, end)| (end - start, -start))
            })
    }
    pub fn clear_frames(&mut self) {
        self.frames.clear();
        self.by_frame.clear();
        self.gpu_frames.clear();
        self.gpu_by_frame.clear();
        self.bytes = 0;
    }
    #[cfg(test)]
    pub fn insert(&mut self, frame: i64, texture: egui::TextureHandle) {
        if self.budget == 0 {
            self.set_budget(DEFAULT_MIB);
        }
        let bytes = texture.size()[0] * texture.size()[1] * 4;
        if bytes > self.budget {
            return;
        }
        self.remove_gpu(frame);
        if let Some(index) = self.frames.iter().position(|(id, _, _)| *id == frame) {
            let (_, _, old) = self.frames.remove(index).unwrap();
            self.bytes -= old;
        }
        self.by_frame.remove(&frame);
        while self.bytes + bytes > self.budget || self.frame_count() >= MAX_FRAMES {
            if !self.evict_oldest() {
                break;
            }
        }
        self.bytes += bytes;
        self.frames.push_back((frame, texture.clone(), bytes));
        self.by_frame.insert(frame, (texture, bytes));
    }

    pub fn insert_gpu(
        &mut self,
        frame: i64,
        texture: Arc<aetherflow_headless::gpu_display::GpuDisplayTexture>,
    ) {
        if self.budget == 0 {
            self.set_budget(DEFAULT_MIB);
        }
        let bytes = texture.width() as usize * texture.height() as usize * 4;
        if bytes > self.budget {
            return;
        }
        self.remove_cpu(frame);
        self.remove_gpu(frame);
        while self.bytes + bytes > self.budget || self.frame_count() >= MAX_FRAMES {
            if !self.evict_oldest() {
                break;
            }
        }
        self.bytes += bytes;
        self.gpu_frames.push_back((frame, texture.clone(), bytes));
        self.gpu_by_frame.insert(frame, (texture, bytes));
    }

    pub(super) fn frame_count(&self) -> usize {
        self.frames.len() + self.gpu_frames.len()
    }

    fn remove_cpu(&mut self, frame: i64) {
        if let Some(index) = self.frames.iter().position(|(id, _, _)| *id == frame) {
            let (_, _, old) = self.frames.remove(index).unwrap();
            self.bytes = self.bytes.saturating_sub(old);
        }
        self.by_frame.remove(&frame);
    }

    fn remove_gpu(&mut self, frame: i64) {
        if let Some(index) = self.gpu_frames.iter().position(|(id, _, _)| *id == frame) {
            let (_, _, old) = self.gpu_frames.remove(index).unwrap();
            self.bytes = self.bytes.saturating_sub(old);
        }
        self.gpu_by_frame.remove(&frame);
    }

    fn evict_oldest(&mut self) -> bool {
        let cpu = self.frames.front().map(|entry| entry.0);
        let gpu = self.gpu_frames.front().map(|entry| entry.0);
        match (cpu, gpu) {
            (Some(frame), Some(gpu_frame)) if frame <= gpu_frame => {
                self.remove_cpu(frame);
                true
            }
            (Some(_), Some(frame)) | (None, Some(frame)) => {
                self.remove_gpu(frame);
                true
            }
            (Some(frame), None) => {
                self.remove_cpu(frame);
                true
            }
            (None, None) => false,
        }
    }
}

/// Background cache fill is useful while idle, but it competes with the exact
/// frames the artist is trying to inspect during playback and scrubbing.
pub fn background_warming_allowed(
    scrubbing: bool,
    playing: bool,
    last_scrub: Option<Instant>,
    now: Instant,
) -> bool {
    !scrubbing
        && !playing
        && last_scrub
            .is_none_or(|last| now.saturating_duration_since(last) >= Duration::from_millis(250))
}

pub(super) fn playback_cache_active(
    item_view: bool,
    ram_fill: bool,
    cached_frame_count: usize,
) -> bool {
    !item_view && (ram_fill || cached_frame_count > 0)
}

/// Keep playback from outrunning its preview worker. The returned boolean
/// tells the caller to reset its wall-clock anchor while the missing frame is
/// rendered; once the exact frame is cached, normal clock-based playback resumes.
pub fn playback_cache_step(
    current: i64,
    desired: i64,
    current_cached: bool,
    desired_cached: bool,
) -> (i64, bool) {
    if desired_cached {
        (desired, false)
    } else if current_cached {
        (desired, true)
    } else {
        (current, true)
    }
}

pub fn ram_preview_step(current: i64, desired: i64, desired_cached: bool) -> (i64, bool) {
    if desired_cached {
        (desired, false)
    } else {
        (current, true)
    }
}

pub fn frame_bytes(width: u32, height: u32, divisor: u32) -> Option<usize> {
    let divisor = divisor.max(1);
    let width = width.div_ceil(divisor) as usize;
    let height = height.div_ceil(divisor) as usize;
    width.checked_mul(height)?.checked_mul(4)
}

pub fn cache_range_bytes(
    width: u32,
    height: u32,
    divisor: u32,
    first: i64,
    last: i64,
) -> Option<usize> {
    if first > last {
        return None;
    }
    let frames = last.checked_sub(first)?.checked_add(1)?;
    frame_bytes(width, height, divisor)?.checked_mul(usize::try_from(frames).ok()?)
}

/// Coalesce frame-level cache state into inclusive spans for inexpensive UI
/// painting. A long comp with ten thousand cached frames should not generate
/// ten thousand draw calls on every timeline repaint.
pub fn cached_ranges(
    frames: impl IntoIterator<Item = i64>,
    first: i64,
    last: i64,
) -> Vec<(i64, i64)> {
    if last < first {
        return Vec::new();
    }
    let mut frames: Vec<_> = frames
        .into_iter()
        .filter(|frame| *frame >= first && *frame <= last)
        .collect();
    frames.sort_unstable();
    frames.dedup();
    let mut ranges: Vec<(i64, i64)> = Vec::new();
    for frame in frames {
        if let Some((_, end)) = ranges.last_mut() {
            if frame <= *end + 1 {
                *end = frame;
                continue;
            }
        }
        ranges.push((frame, frame));
    }
    ranges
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
    fn display_extent_tracks_physical_viewer_size_and_preserves_odd_edges() {
        assert_eq!(
            display_extent([5, 3], [5, 3], [3.2, 3.2], 1.0, 1.0, 1),
            [4, 2]
        );
        assert_eq!(
            display_extent([960, 540], [1920, 1080], [960.0, 540.0], 1.0, 1.0, 2),
            [960, 540]
        );
    }

    #[test]
    fn display_extent_keeps_full_samples_at_one_to_one_or_zoom_in() {
        assert_eq!(
            display_extent([5, 3], [5, 3], [10.0, 10.0], 1.0, 1.0, 1),
            [5, 3]
        );
        assert_eq!(
            display_extent([5, 3], [5, 3], [3.2, 3.2], 2.0, 1.0, 1),
            [5, 3]
        );
        assert_eq!(
            display_extent([3, 2], [5, 3], [3.2, 3.2], 1.0, 1.0, 2),
            [3, 2]
        );
    }

    #[test]
    #[ignore = "requires a native Metal or DX12 GPU; verifies the visible cache count includes GPU textures"]
    fn cache_frame_count_includes_gpu_only_mixed_replacement_and_eviction() {
        use aetherflow_headless::gpu_frame::GpuFrame;

        let image = render::Image {
            role: render::ImageRole::Color,
            width: 1,
            height: 1,
            time: Time::new(0, 1).unwrap(),
            pixels: vec![[0.25, 0.5, 0.75, 1.0]],
        };
        let source = GpuFrame::upload_image(&image, 32, false).unwrap();
        let display = Arc::new(
            aetherflow_headless::gpu_display::prepare_canvas_sized(&source, 1, 1, &|| false)
                .unwrap(),
        );

        let mut cache = Cache {
            budget: 8,
            ..Default::default()
        };
        cache.insert_gpu(0, display.clone());
        assert_eq!(cache.frame_count(), 1, "GPU-only cache entry is counted");
        assert_eq!(cache.frames.len(), 0, "no CPU texture was inserted");
        assert_eq!(cache.cached_count_in_range(0, 2), 1);
        assert!(cache.contains(0));
        assert_eq!(cached_ranges(cache.cached_frames(), 0, 2), vec![(0, 0)]);

        let context = egui::Context::default();
        let cpu_image = egui::ColorImage::new([1, 1], vec![Color32::WHITE]);
        cache.insert(
            1,
            context.load_texture("mixed-cache", cpu_image, Default::default()),
        );
        assert_eq!(
            cache.frame_count(),
            2,
            "mixed GPU and CPU entries are counted"
        );
        assert_eq!(cache.cached_count_in_range(0, 1), 2);
        cache.insert_gpu(1, display.clone());
        assert_eq!(
            cache.frame_count(),
            2,
            "same-frame GPU replacement is not double-counted"
        );
        assert_eq!(cache.cached_count_in_range(0, 1), 2);
        assert!(cache.get(1).is_none());
        assert!(cache.get_gpu(1).is_some());

        cache.insert_gpu(2, display);
        assert_eq!(
            cache.frame_count(),
            2,
            "oldest GPU entry is evicted at the byte budget"
        );
        assert!(!cache.contains(0));
        assert!(cache.contains(1));
        assert!(cache.contains(2));
        assert_eq!(cache.cached_count_in_range(0, 2), 2);
    }

    #[test]
    fn cache_index_tracks_insert_eviction_clear_and_purge() {
        let ctx = egui::Context::default();
        let mut cache = Cache {
            budget: 8,
            ..Default::default()
        };
        for frame in 0..2 {
            let image = egui::ColorImage::new([1, 1], vec![Color32::WHITE]);
            cache.insert(
                frame,
                ctx.load_texture(format!("cache-{frame}"), image, Default::default()),
            );
        }
        assert!(cache.get(0).is_some());
        assert!(cache.get(1).is_some());
        let image = egui::ColorImage::new([1, 1], vec![Color32::WHITE]);
        cache.insert(2, ctx.load_texture("cache-2", image, Default::default()));
        assert!(cache.get(0).is_none());
        assert!(cache.get(1).is_some());
        assert!(cache.get(2).is_some());
        cache.clear_frames();
        assert!(cache.get(1).is_none());
        assert_eq!(cache.bytes, 0);
        let image = egui::ColorImage::new([1, 1], vec![Color32::WHITE]);
        cache.insert(3, ctx.load_texture("cache-3", image, Default::default()));
        cache.purge();
        assert!(cache.get(3).is_none());
        assert!(cache.frames.is_empty());
    }

    #[test]
    fn playback_waits_for_a_missing_frame_instead_of_skipping_past_worker() {
        assert_eq!(playback_cache_step(10, 11, true, false), (11, true));
        assert_eq!(playback_cache_step(11, 12, false, false), (11, true));
        assert_eq!(playback_cache_step(12, 13, true, true), (13, false));
    }

    #[test]
    fn ram_preview_holds_at_the_cache_frontier_and_cache_ranges_are_contiguous() {
        assert_eq!(ram_preview_step(10, 11, false), (10, true));
        assert_eq!(ram_preview_step(10, 11, true), (11, false));

        let ctx = egui::Context::default();
        let mut cache = Cache::default();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            for frame in [4, 5, 6, 9, 10] {
                let image = egui::ColorImage::new([1, 1], vec![Color32::WHITE]);
                cache.insert(
                    frame,
                    ui.ctx()
                        .load_texture(format!("span-{frame}"), image, Default::default()),
                );
            }
        });
        output.textures_delta.clear();
        assert_eq!(cache.contiguous_span(0, 12, 5), Some((4, 6)));
        assert_eq!(cache.contiguous_span(0, 12, 8), Some((4, 6)));
        assert_eq!(cache.contiguous_span(4, 6, 5), Some((4, 6)));
        assert!(cache.contains_range(4, 6));
        assert!(!cache.contains_range(4, 7));
    }

    #[test]
    fn cache_capacity_estimate_accounts_for_preview_quality_and_range_length() {
        assert_eq!(frame_bytes(1920, 1080, 1), Some(8_294_400));
        assert_eq!(frame_bytes(1920, 1080, 2), Some(2_073_600));
        assert_eq!(frame_bytes(1920, 1080, 4), Some(518_400));
        assert_eq!(cache_range_bytes(1920, 1080, 2, 10, 33), Some(49_766_400));
        assert_eq!(cache_range_bytes(1920, 1080, 2, 33, 10), None);
    }

    #[test]
    fn exact_cached_playhead_frame_is_presented_without_rendering_again() {
        let (tx, requests) = mpsc::sync_channel(1);
        let (_results, rx) = mpsc::sync_channel(1);
        let mut studio = Studio::from_parts(tx, rx, std::env::temp_dir());
        let snapshot = studio.session.snapshot();
        studio.preview_cache.scope = Some((snapshot.session_id, snapshot.revision));
        let ctx = egui::Context::default();
        let image = egui::ColorImage::new([1, 1], vec![Color32::WHITE]);
        studio.preview_cache.insert(
            0,
            ctx.load_texture("cached-playhead", image, Default::default()),
        );
        studio.preview_cache.warming = false;

        studio.request_render(&ctx);

        assert_eq!(
            studio.shown,
            Some((snapshot.session_id, snapshot.revision, 0))
        );
        assert!(studio.texture.is_some());
        assert!(studio.requested.is_none());
        assert!(matches!(
            requests.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
    }

    #[test]
    fn background_cache_fill_yields_to_scrubbing_playback_and_scrub_cooldown() {
        let now = Instant::now();
        assert!(!background_warming_allowed(true, false, None, now));
        assert!(!background_warming_allowed(false, true, None, now));
        assert!(!background_warming_allowed(false, false, Some(now), now));
        assert!(background_warming_allowed(
            false,
            false,
            Some(now - Duration::from_millis(251)),
            now,
        ));
        assert!(background_warming_allowed(false, false, None, now));
    }

    #[test]
    fn cached_frame_marks_are_coalesced_and_clipped() {
        assert_eq!(
            cached_ranges([0, 1, 2, 5, 6, 9], 1, 7),
            vec![(1, 2), (5, 6)]
        );
        assert!(cached_ranges([0, 1], 2, 1).is_empty());
    }

    #[test]
    fn purge_rejects_inflight_pre_purge_frames_and_restarts_automatic_cache() {
        let (tx, _) = mpsc::sync_channel(1);
        let (results, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let snap = s.session.snapshot();
        s.preview_cache.purge();
        results
            .send(RenderResult {
                divisor: 1,
                view: None,
                generation: 0,
                session: snap.session_id,
                revision: snap.revision,
                frame: 0,
                started: Instant::now(),
                priority: RenderPriority::Foreground,
                ticket: s.render_epochs.ticket(),
                result: RenderOutcome::Ready(
                    egui::ColorImage::new([1, 1], vec![Color32::WHITE]),
                    "test".into(),
                ),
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
        assert_eq!(cache.frames.len(), 125);
        assert!(cache.get(0).is_some());
        cache.budget = 16;
        let image = egui::ColorImage::new([1, 1], vec![Color32::WHITE]);
        cache.insert(125, ctx.load_texture("eviction", image, Default::default()));
        assert_eq!(cache.bytes, 16);
        assert_eq!(cache.frames.len(), 4);
        assert!(cache.get(0).is_none());
        assert!(cache.get(124).is_some());
        cache.reset_scope((1, 2));
        assert_eq!(cache.bytes, 0);
        assert!(cache.frames.is_empty());
    }
}

/// Preview-only resolution. The document and export evaluator are untouched.
pub fn divisor(value: u32) -> u32 {
    if [1, 2, 4].contains(&value) {
        value
    } else {
        1
    }
}
pub fn quality_name(value: u32) -> &'static str {
    match divisor(value) {
        2 => "Half",
        4 => "Quarter",
        _ => "Full",
    }
}
#[cfg(test)]
pub fn render_reduced(doc: &Document, time: Time, quality: u32) -> Result<render::Image, String> {
    render_reduced_cancelable(doc, time, quality, &|| false)
}
#[cfg(test)]
pub fn render_reduced_cancelable(
    doc: &Document,
    time: Time,
    quality: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<render::Image, String> {
    let q = divisor(quality);
    let size = [
        doc.composition().width.div_ceil(q),
        doc.composition().height.div_ceil(q),
    ];
    // Graphs own their output coordinate systems; keep their evaluation unchanged.
    if aetherflow_headless::node_graph::active(doc) {
        let full = render::at_time_cancelable(doc, time, cancelled).map_err(|e| e.to_string())?;
        let mut image = render::Image {
            role: Default::default(),
            time,
            width: size[0],
            height: size[1],
            pixels: vec![[0.; 4]; (size[0] * size[1]) as usize],
        };
        for y in 0..size[1] {
            if y.is_multiple_of(8) && cancelled() {
                return Err("RENDER_SUPERSEDED: preview was superseded".into());
            }
            for x in 0..size[0] {
                let mut n = 0.;
                let mut sum = [0.; 4];
                for yy in y * q..((y + 1) * q).min(full.height) {
                    for xx in x * q..((x + 1) * q).min(full.width) {
                        for (a, b) in sum
                            .iter_mut()
                            .zip(full.pixels[(yy * full.width + xx) as usize])
                        {
                            *a += b;
                        }
                        n += 1.;
                    }
                }
                image.pixels[(y * size[0] + x) as usize] = sum.map(|v| v / n);
            }
        }
        Ok(image)
    } else {
        render::viewport_cancelable(doc, time, [0.; 2], 1. / q as f64, size, cancelled)
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod resolution_tests {
    use super::*;
    #[test]
    fn preview_resolution_preserves_authored_document_and_projection() {
        let mut doc = editor::blank();
        let c = doc.composition_mut();
        c.width = 128;
        c.height = 96;
        let l = &mut c.layers[0];
        l.position = [32., 24.];
        l.size = [64., 48.];
        l.tracks.clear();
        l.color_linear = [1., 0., 0., 1.];
        let before = doc.clone();
        let t = Time::new(0, 1).unwrap();
        for q in [1, 2, 4] {
            let im = render_reduced(&doc, t, q).unwrap();
            assert_eq!([im.width, im.height], [128 / q, 96 / q]);
            assert_eq!(
                im.pixels[((48 / q) * im.width + 64 / q) as usize],
                [1., 0., 0., 1.]
            );
            assert_eq!(im.pixels[0], [0.; 4]);
        }
        assert_eq!(doc, before);
        assert_eq!(divisor(0), 1);
        assert_eq!(divisor(3), 1);
    }
    #[test]
    fn quality_change_invalidates_inflight_and_cached_frames() {
        let (tx, _) = mpsc::sync_channel(1);
        let (results, rx) = mpsc::sync_channel(1);
        let mut s = Studio::from_parts(tx, rx, std::env::temp_dir());
        let snap = s.session.snapshot();
        let ctx = egui::Context::default();
        s.request_render(&ctx);
        results
            .send(RenderResult {
                divisor: 1,
                view: None,
                generation: s.preview_cache.generation,
                session: snap.session_id,
                revision: snap.revision,
                frame: s.frame,
                started: Instant::now(),
                priority: RenderPriority::Foreground,
                ticket: s.render_epochs.ticket(),
                result: RenderOutcome::Ready(
                    egui::ColorImage::new([1, 1], vec![Color32::WHITE]),
                    "full".into(),
                ),
            })
            .unwrap();
        s.ux.prefs.preview_divisor = 4;
        s.request_render(&ctx);
        assert!(s.texture.is_none());
        assert!(s.preview_cache.frames.is_empty());
        assert_eq!(s.stale_count, 1);
    }
}
