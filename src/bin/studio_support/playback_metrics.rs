use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const MAX_SAMPLES: usize = 10_000;
const MAX_MATCHED_EXPECTED_SERIALS: usize = 10_000;
const MAX_ERRORS: usize = 128;
const MAX_ERROR_CHARS: usize = 512;
static NEXT_RUN_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ViewerRoute {
    Timeline,
    NodeCanvas,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum TextureSource {
    TimelineCacheCpu,
    TimelineCacheGpu,
    TimelineAdaptiveCacheGpu,
    TimelineFreshGpu,
    NodeCacheGpu,
    NodeFreshGpu,
}

#[derive(Clone, Debug)]
pub(super) struct PlaybackSpec {
    pub route: ViewerRoute,
    pub viewer_target: String,
    pub session: u64,
    pub revision: u64,
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub divisor: u32,
    pub range_first: i64,
    pub range_last: i64,
    pub initial_frame: i64,
    pub cached_frames_at_start: usize,
    pub started: Instant,
}

pub(super) fn timeline_initial_frame(initial_frame: i64, first: i64, last: i64) -> i64 {
    if first <= last {
        initial_frame.clamp(first, last)
    } else {
        initial_frame
    }
}

impl PlaybackSpec {
    fn same_scope(&self, other: &Self) -> bool {
        self.route == other.route
            && self.viewer_target == other.viewer_target
            && self.session == other.session
            && self.revision == other.revision
            && self.width == other.width
            && self.height == other.height
            && self.fps_num == other.fps_num
            && self.fps_den == other.fps_den
            && self.divisor == other.divisor
            && self.range_first == other.range_first
            && self.range_last == other.range_last
    }

    fn expected_at(&self, now: Instant) -> (u64, i64) {
        let span = self
            .range_last
            .saturating_sub(self.range_first)
            .saturating_add(1);
        let fps = if self.fps_num == 0 || self.fps_den == 0 {
            0.0
        } else {
            f64::from(self.fps_num) / f64::from(self.fps_den)
        };
        if span <= 0 || !fps.is_finite() || fps <= 0.0 {
            return (0, self.initial_frame);
        }
        let elapsed = now.saturating_duration_since(self.started).as_secs_f64();
        let serial = (elapsed * fps).floor().max(0.0).min(i64::MAX as f64) as u64;
        let offset = self
            .initial_frame
            .saturating_sub(self.range_first)
            .saturating_add(serial as i64)
            .rem_euclid(span);
        (serial, self.range_first.saturating_add(offset))
    }
}

#[derive(Clone, Debug, Serialize)]
struct RunHeader {
    schema: u32,
    run_id: u64,
    route: ViewerRoute,
    viewer_target: String,
    session: u64,
    revision: u64,
    width: u32,
    height: u32,
    source_fps_num: u32,
    source_fps_den: u32,
    divisor: u32,
    range_first: i64,
    range_last: i64,
    total_frames: u64,
    initial_frame: i64,
    cached_frames_at_start: usize,
    started_unix_ms: u128,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum SampleKind {
    TextureSelection,
    UiObservation,
}

#[derive(Clone, Debug, Serialize)]
struct Sample {
    kind: SampleKind,
    elapsed_ms: f64,
    expected_serial: u64,
    expected_frame: i64,
    displayed_frame: Option<i64>,
    requested_frame: Option<i64>,
    cached_frame_count: Option<usize>,
    source: Option<TextureSource>,
}

#[derive(Clone, Debug, Serialize)]
struct TraceError {
    elapsed_ms: f64,
    code: String,
    message: String,
}

#[derive(Clone, Debug, Serialize)]
struct RunStats {
    wall_duration_ms: f64,
    texture_selections: u64,
    displayed_frame_transitions: u64,
    gui_selected_transition_fps: f64,
    ui_observations: u64,
    repeated_frame_observations: u64,
    expected_clock_ticks_without_observed_match: u64,
    stale_display_observation_ms: f64,
    texture_selections_by_source: BTreeMap<String, u64>,
    dropped_samples: u64,
    dropped_errors: u64,
}

#[derive(Clone, Debug, Serialize)]
struct RunOutput {
    header: RunHeader,
    end_reason: String,
    stats: RunStats,
    samples: Vec<Sample>,
    errors: Vec<TraceError>,
    fps_note: &'static str,
    definitions: &'static str,
}

struct ActiveRun {
    spec: PlaybackSpec,
    scope_started: Instant,
    expected_serial_origin: u64,
    header: RunHeader,
    samples: Vec<Sample>,
    errors: Vec<TraceError>,
    dropped_samples: u64,
    dropped_errors: u64,
    selection_count: u64,
    transition_count: u64,
    observations: u64,
    repeated_observations: u64,
    expected_clock_ticks_without_match: u64,
    stale_display_observation_ms: f64,
    selections_by_source: BTreeMap<String, u64>,
    last_selected_frame: Option<i64>,
    last_selected_source: Option<TextureSource>,
    last_observation: Option<(Instant, u64, Option<i64>)>,
    next_expected_serial: u64,
    matched_expected_serials: BTreeSet<u64>,
}

pub(super) struct PlaybackMetrics {
    output_dir: Option<PathBuf>,
    active: Option<ActiveRun>,
}

impl PlaybackMetrics {
    pub fn from_env() -> Self {
        let output_dir = admitted_directory(std::env::var_os("AFS_PLAYBACK_TRACE_DIR"));
        Self {
            output_dir,
            active: None,
        }
    }

    pub fn enabled(&self) -> bool {
        self.output_dir.is_some()
    }

    /// `None` ends the current run. A changed route/revision/quality/range ends
    /// the old run before opening a new one, provided playback remains active.
    pub fn sync(&mut self, spec: Option<PlaybackSpec>) {
        if self.output_dir.is_none() {
            return;
        }
        let end_reason = match (&self.active, &spec) {
            (Some(active), Some(spec)) if !active.spec.same_scope(spec) => {
                Some(if active.spec.route != spec.route {
                    "viewer_route_change"
                } else if active.spec.session != spec.session
                    || active.spec.revision != spec.revision
                {
                    "session_or_revision_change"
                } else {
                    "quality_or_playback_scope_change"
                })
            }
            (Some(_), None) => Some("playback_stopped"),
            _ => None,
        };
        if let Some(reason) = end_reason {
            self.finish(reason);
        }
        if self.active.is_none() {
            if let Some(spec) = spec {
                self.begin(spec);
            }
        }
    }

    pub fn end_if_route_changed(&mut self, route: Option<ViewerRoute>) {
        if self
            .active
            .as_ref()
            .is_some_and(|active| Some(active.spec.route) != route)
        {
            self.finish("viewer_route_change");
        }
    }

    pub fn select_texture(
        &mut self,
        displayed_frame: i64,
        requested_frame: Option<i64>,
        source: TextureSource,
        now: Instant,
    ) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        if active.last_selected_frame == Some(displayed_frame) {
            return;
        }
        let (expected_serial, expected_frame) = active.expected_at(now);
        if displayed_frame == expected_frame {
            active.remember_match(expected_serial);
        }
        active.selection_count = active.selection_count.saturating_add(1);
        if active
            .last_selected_frame
            .is_some_and(|previous| previous != displayed_frame)
        {
            active.transition_count = active.transition_count.saturating_add(1);
        }
        *active
            .selections_by_source
            .entry(source_name(source).to_owned())
            .or_default() += 1;
        active.last_selected_frame = Some(displayed_frame);
        active.last_selected_source = Some(source);
        active.push_sample(Sample {
            kind: SampleKind::TextureSelection,
            elapsed_ms: active.elapsed_ms(now),
            expected_serial,
            expected_frame,
            displayed_frame: Some(displayed_frame),
            requested_frame,
            cached_frame_count: None,
            source: Some(source),
        });
    }

    /// One observation per active viewer UI update. These samples are separate
    /// from texture commits, so held frames never inflate cache/fresh counts.
    pub fn observe(
        &mut self,
        displayed_frame: Option<i64>,
        requested_frame: Option<i64>,
        cached_frame_count: usize,
        now: Instant,
    ) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        if active.observations == 0 {
            // Scope changes can invalidate the cache after sync captures its
            // previous count. The first UI observation is the authoritative
            // count for this measured viewer scope.
            active.header.cached_frames_at_start = cached_frame_count;
        }
        let (expected_serial, expected_frame) = active.expected_at(now);
        if displayed_frame == Some(expected_frame) {
            active.remember_match(expected_serial);
        }
        // A texture can arrive later in the current tick, so only settle older
        // slots here. The current slot is settled at the next tick or run end.
        active.settle_expected_through(expected_serial.saturating_sub(1));
        if let Some((last_at, last_serial, last_displayed)) = active.last_observation {
            let elapsed_ms = now.saturating_duration_since(last_at).as_secs_f64() * 1000.0;
            if last_displayed == displayed_frame
                && expected_serial > last_serial
                && displayed_frame != Some(expected_frame)
            {
                active.repeated_observations = active.repeated_observations.saturating_add(1);
                if elapsed_ms.is_finite() {
                    active.stale_display_observation_ms += elapsed_ms.max(0.0);
                }
            }
        }
        active.observations = active.observations.saturating_add(1);
        active.last_observation = Some((now, expected_serial, displayed_frame));
        active.push_sample(Sample {
            kind: SampleKind::UiObservation,
            elapsed_ms: active.elapsed_ms(now),
            expected_serial,
            expected_frame,
            displayed_frame,
            requested_frame,
            cached_frame_count: Some(cached_frame_count),
            source: active.last_selected_source,
        });
    }

    pub fn record_error(&mut self, code: &str, message: &str, now: Instant) {
        let Some(active) = self.active.as_mut() else {
            return;
        };
        if active.errors.len() >= MAX_ERRORS {
            active.dropped_errors = active.dropped_errors.saturating_add(1);
            return;
        }
        active.errors.push(TraceError {
            elapsed_ms: active.elapsed_ms(now),
            code: bounded_string(code, 64),
            message: bounded_string(message, MAX_ERROR_CHARS),
        });
    }

    pub fn finish(&mut self, reason: &str) {
        let (Some(directory), Some(active)) = (self.output_dir.clone(), self.active.take()) else {
            return;
        };
        let now = Instant::now();
        let (last_expected_serial, _) = active.expected_at(now);
        let mut active = active;
        active.settle_expected_through(last_expected_serial.saturating_sub(1));
        let duration_ms = active.elapsed_ms(now);
        let output = RunOutput {
            header: active.header,
            end_reason: bounded_string(reason, 64),
            stats: RunStats {
                wall_duration_ms: duration_ms,
                texture_selections: active.selection_count,
                displayed_frame_transitions: active.transition_count,
                gui_selected_transition_fps: if duration_ms > 0.0 {
                    active.transition_count as f64 / (duration_ms / 1000.0)
                } else {
                    0.0
                },
                ui_observations: active.observations,
                repeated_frame_observations: active.repeated_observations,
                expected_clock_ticks_without_observed_match: active
                    .expected_clock_ticks_without_match,
                stale_display_observation_ms: active.stale_display_observation_ms,
                texture_selections_by_source: active.selections_by_source,
                dropped_samples: active.dropped_samples,
                dropped_errors: active.dropped_errors,
            },
            samples: active.samples,
            errors: active.errors,
            fps_note: "GUI texture-selection transition rate; not physical display scanout FPS.",
            definitions: "A texture selection is recorded only when the displayed frame ID changes. A UI observation is recorded once per active viewer update and carries the cached-frame count at that time. Repeated-frame observations count updates where the wall-clock expected frame advances while the same different frame remains selected. Expected clock ticks without an observed match count source-FPS wall-clock frame slots with no matching texture selection or UI observation; this is not proof of physical scanout drops. Selection source counts exclude UI observations. Expected frames follow the active playback clock; expected serials and elapsed times are local to this route/quality scope, independent of Timeline cache-stall resets.",
        };
        let sequence = NEXT_RUN_ID.fetch_add(1, Ordering::Relaxed);
        let _ = thread::Builder::new()
            .name("aetherflow-playback-trace-writer".into())
            .spawn(move || write_run(&directory, sequence, &output));
    }

    fn begin(&mut self, spec: PlaybackSpec) {
        if self.output_dir.is_none() {
            return;
        }
        let run_id = NEXT_RUN_ID.fetch_add(1, Ordering::Relaxed);
        let scope_started = Instant::now();
        let scope_started_wall = SystemTime::now();
        let started_unix_ms = scope_started_wall
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let (expected_serial_origin, scope_initial_frame) = spec.expected_at(scope_started);
        let total_frames = spec
            .range_last
            .saturating_sub(spec.range_first)
            .saturating_add(1)
            .max(0) as u64;
        self.active = Some(ActiveRun {
            scope_started,
            expected_serial_origin,
            header: RunHeader {
                schema: 1,
                run_id,
                route: spec.route,
                viewer_target: spec.viewer_target.clone(),
                session: spec.session,
                revision: spec.revision,
                width: spec.width,
                height: spec.height,
                source_fps_num: spec.fps_num,
                source_fps_den: spec.fps_den,
                divisor: spec.divisor,
                range_first: spec.range_first,
                range_last: spec.range_last,
                total_frames,
                initial_frame: scope_initial_frame,
                cached_frames_at_start: spec.cached_frames_at_start,
                started_unix_ms,
            },
            spec,
            samples: Vec::new(),
            errors: Vec::new(),
            dropped_samples: 0,
            dropped_errors: 0,
            selection_count: 0,
            transition_count: 0,
            observations: 0,
            repeated_observations: 0,
            expected_clock_ticks_without_match: 0,
            stale_display_observation_ms: 0.0,
            selections_by_source: BTreeMap::new(),
            last_selected_frame: None,
            last_selected_source: None,
            last_observation: None,
            next_expected_serial: 1,
            matched_expected_serials: BTreeSet::new(),
        });
    }
}

impl ActiveRun {
    fn expected_at(&self, now: Instant) -> (u64, i64) {
        let (serial, frame) = self.spec.expected_at(now);
        (serial.saturating_sub(self.expected_serial_origin), frame)
    }

    fn elapsed_ms(&self, now: Instant) -> f64 {
        now.saturating_duration_since(self.scope_started)
            .as_secs_f64()
            * 1000.0
    }

    fn push_sample(&mut self, sample: Sample) {
        if self.samples.len() >= MAX_SAMPLES {
            self.dropped_samples = self.dropped_samples.saturating_add(1);
        } else {
            self.samples.push(sample);
        }
    }

    fn settle_expected_through(&mut self, through_serial: u64) {
        if through_serial < self.next_expected_serial {
            return;
        }
        let slots = through_serial - self.next_expected_serial + 1;
        let matched = self
            .matched_expected_serials
            .range(self.next_expected_serial..=through_serial)
            .count() as u64;
        self.expected_clock_ticks_without_match = self
            .expected_clock_ticks_without_match
            .saturating_add(slots.saturating_sub(matched));
        self.next_expected_serial = through_serial.saturating_add(1);
        self.matched_expected_serials
            .retain(|serial| *serial >= self.next_expected_serial);
    }

    fn remember_match(&mut self, serial: u64) {
        if self.matched_expected_serials.contains(&serial)
            || self.matched_expected_serials.len() < MAX_MATCHED_EXPECTED_SERIALS
        {
            self.matched_expected_serials.insert(serial);
        }
    }
}

fn admitted_directory(value: Option<OsString>) -> Option<PathBuf> {
    let path = PathBuf::from(value?);
    path.is_absolute().then_some(path)
}

fn source_name(source: TextureSource) -> &'static str {
    match source {
        TextureSource::TimelineCacheCpu => "timeline_cache_cpu",
        TextureSource::TimelineCacheGpu => "timeline_cache_gpu",
        TextureSource::TimelineAdaptiveCacheGpu => "timeline_adaptive_cache_gpu",
        TextureSource::TimelineFreshGpu => "timeline_fresh_gpu",
        TextureSource::NodeCacheGpu => "node_cache_gpu",
        TextureSource::NodeFreshGpu => "node_fresh_gpu",
    }
}

pub(super) fn trace_error_code(message: &str, fallback: &'static str) -> &'static str {
    if message.contains("GPU_RESOURCE_BUDGET") {
        "GPU_RESOURCE_BUDGET"
    } else {
        fallback
    }
}

fn bounded_string(value: &str, max_chars: usize) -> String {
    value.chars().take(max_chars).collect()
}

fn write_run(directory: &Path, sequence: u64, output: &RunOutput) {
    if fs::create_dir_all(directory).is_err() {
        return;
    }
    let wall = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    for collision in 0..32u8 {
        let path = directory.join(format!(
            "aetherflow-playback-{}-{}-{}-{}.json",
            wall,
            std::process::id(),
            sequence,
            collision
        ));
        let Ok(mut file) = OpenOptions::new().write(true).create_new(true).open(path) else {
            continue;
        };
        let _ = serde_json::to_writer_pretty(&mut file, output);
        let _ = file.write_all(b"\n");
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
    use std::time::Duration;

    fn spec(start: Instant, initial_frame: i64, range: (i64, i64)) -> PlaybackSpec {
        PlaybackSpec {
            route: ViewerRoute::Timeline,
            viewer_target: "fixture".into(),
            session: 1,
            revision: 2,
            width: 1920,
            height: 1080,
            fps_num: 24,
            fps_den: 1,
            divisor: 1,
            range_first: range.0,
            range_last: range.1,
            initial_frame,
            cached_frames_at_start: 0,
            started: start,
        }
    }

    #[test]
    fn expected_wall_clock_frame_does_not_follow_a_held_timeline_playhead_and_wraps() {
        let start = Instant::now();
        let spec = spec(start, 34, (0, 35));
        assert_eq!(spec.expected_at(start + Duration::from_millis(83)), (1, 35));
        assert_eq!(spec.expected_at(start + Duration::from_millis(125)), (3, 1));
    }

    #[test]
    fn timeline_start_frame_is_clamped_to_playback_range() {
        let start = Instant::now();
        let range = (10, 20);
        for (initial, expected) in [(4, 10), (15, 15), (24, 20)] {
            let normalized = timeline_initial_frame(initial, range.0, range.1);
            assert_eq!(normalized, expected);
            let playback = spec(start, normalized, range);
            assert_eq!(playback.expected_at(start), (0, expected));
        }
    }

    #[test]
    fn changed_scope_rebases_trace_clock_and_first_observation_cache_count() {
        let playback_started = Instant::now() - Duration::from_secs(80);
        let mut stale_spec = spec(playback_started, 0, (0, 35));
        stale_spec.cached_frames_at_start = 36;
        stale_spec.divisor = 2;
        let mut metrics = PlaybackMetrics {
            output_dir: Some(PathBuf::from("/tmp")),
            active: None,
        };
        metrics.begin(stale_spec);

        let mut changed_spec = spec(playback_started, 0, (0, 35));
        changed_spec.cached_frames_at_start = 36;
        changed_spec.divisor = 1;
        metrics.active = None; // Discard the prior test scope without spawning its writer.
        metrics.begin(changed_spec);

        let scope_started = metrics.active.as_ref().unwrap().scope_started;
        let expected_frame_at_scope = metrics
            .active
            .as_ref()
            .unwrap()
            .spec
            .expected_at(scope_started)
            .1;
        {
            let active = metrics.active.as_ref().unwrap();
            assert_eq!(active.elapsed_ms(scope_started), 0.0);
            assert_eq!(
                active.expected_at(scope_started),
                (0, expected_frame_at_scope)
            );
            assert_eq!(active.header.initial_frame, expected_frame_at_scope);
            assert!(active.header.started_unix_ms > 0);
        }

        metrics.select_texture(
            expected_frame_at_scope,
            None,
            TextureSource::TimelineFreshGpu,
            scope_started,
        );
        assert_eq!(
            metrics
                .active
                .as_ref()
                .unwrap()
                .header
                .cached_frames_at_start,
            36,
            "sync may capture the stale count before cache invalidation is observed"
        );
        metrics.observe(Some(expected_frame_at_scope), None, 0, scope_started);
        let active = metrics.active.as_ref().unwrap();
        assert_eq!(active.header.cached_frames_at_start, 0);
        assert_eq!(active.samples[0].elapsed_ms, 0.0);
        assert_eq!(active.samples[0].expected_serial, 0);
        assert_eq!(active.samples[0].expected_frame, expected_frame_at_scope);
        assert_eq!(active.samples[1].elapsed_ms, 0.0);
        assert_eq!(active.samples[1].expected_serial, 0);
        assert_eq!(active.samples[1].expected_frame, expected_frame_at_scope);
        assert_eq!(active.expected_clock_ticks_without_match, 0);
    }

    #[test]
    fn selection_sources_count_commits_not_ui_observations() {
        let start = Instant::now();
        let mut metrics = PlaybackMetrics {
            output_dir: Some(PathBuf::from("/tmp")),
            active: None,
        };
        metrics.sync(Some(spec(start, 0, (0, 35))));
        metrics.select_texture(0, None, TextureSource::TimelineCacheGpu, start);
        metrics.observe(Some(0), None, 0, start + Duration::from_millis(1));
        metrics.observe(Some(0), Some(1), 1, start + Duration::from_millis(45));
        metrics.select_texture(
            1,
            Some(1),
            TextureSource::TimelineFreshGpu,
            start + Duration::from_millis(46),
        );
        metrics.observe(Some(1), None, 1, start + Duration::from_millis(85));
        let active = metrics.active.as_ref().unwrap();
        assert_eq!(active.selection_count, 2);
        assert_eq!(
            active.selections_by_source.get("timeline_cache_gpu"),
            Some(&1)
        );
        assert_eq!(
            active.selections_by_source.get("timeline_fresh_gpu"),
            Some(&1)
        );
        assert!(active.repeated_observations > 0);
        assert_eq!(active.expected_clock_ticks_without_match, 0);
    }

    #[test]
    fn a_late_texture_can_match_the_current_wall_clock_tick() {
        let start = Instant::now();
        let mut metrics = PlaybackMetrics {
            output_dir: Some(PathBuf::from("/tmp")),
            active: None,
        };
        metrics.sync(Some(spec(start, 0, (0, 35))));
        metrics.observe(Some(0), Some(1), 1, start + Duration::from_millis(45));
        assert_eq!(metrics.active.as_ref().unwrap().next_expected_serial, 1);
        metrics.select_texture(
            1,
            Some(1),
            TextureSource::TimelineFreshGpu,
            start + Duration::from_millis(46),
        );
        metrics.observe(Some(1), Some(2), 2, start + Duration::from_millis(85));
        assert_eq!(
            metrics
                .active
                .as_ref()
                .unwrap()
                .expected_clock_ticks_without_match,
            0
        );
    }

    #[test]
    fn finish_does_not_count_a_partial_current_tick_as_missing() {
        let start = Instant::now();
        let mut metrics = PlaybackMetrics {
            output_dir: Some(PathBuf::from("/tmp")),
            active: None,
        };
        metrics.sync(Some(spec(start, 0, (0, 35))));
        let mut active = metrics.active.take().unwrap();
        let (last_expected_serial, _) = active.expected_at(start + Duration::from_millis(45));
        active.settle_expected_through(last_expected_serial.saturating_sub(1));
        assert_eq!(active.expected_clock_ticks_without_match, 0);
        assert_eq!(active.next_expected_serial, 1);
    }

    #[test]
    fn sample_and_error_buffers_are_bounded_with_overflow_counts() {
        let start = Instant::now();
        let mut metrics = PlaybackMetrics {
            output_dir: Some(PathBuf::from("/tmp")),
            active: None,
        };
        metrics.sync(Some(spec(start, 0, (0, 35))));
        for index in 0..=MAX_SAMPLES {
            metrics.observe(
                Some((index % 36) as i64),
                None,
                index,
                start + Duration::from_millis(index as u64),
            );
        }
        for _ in 0..=MAX_ERRORS {
            metrics.record_error("GPU_RESOURCE_BUDGET", "bounded test diagnostic", start);
        }
        let active = metrics.active.as_ref().unwrap();
        assert_eq!(active.samples.len(), MAX_SAMPLES);
        assert_eq!(active.dropped_samples, 1);
        assert_eq!(active.errors.len(), MAX_ERRORS);
        assert_eq!(active.dropped_errors, 1);
    }

    #[test]
    fn only_absolute_opt_in_paths_are_admitted() {
        assert_eq!(admitted_directory(None), None);
        assert_eq!(
            admitted_directory(Some(OsString::from("relative/traces"))),
            None
        );
        assert_eq!(
            admitted_directory(Some(OsString::from("/private/tmp/aetherflow-traces"))),
            Some(PathBuf::from("/private/tmp/aetherflow-traces"))
        );
        assert!(Path::new(OsStr::new("relative/traces")).is_relative());
    }
}
