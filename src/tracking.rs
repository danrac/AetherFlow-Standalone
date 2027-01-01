//! Durable point measurements and explicit, undoable animation baking.
use crate::{
    document::{Document, Key, Time, Track},
    editor, error, evaluate,
    gpu_tracking::{self, Pyramid},
    media, parenting, Result,
};
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
type Template = Option<(Arc<Pyramid>, [f64; 2], [f64; 2])>;
pub const EXT: &str = "org.aetherflow.point-tracking";
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    pub frame: i64,
    pub center: [f64; 2],
    pub offset: [f64; 2],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub frame: i64,
    pub source: media::FrameIdentity,
    pub center: [f64; 2],
    pub offset: [f64; 2],
    pub valid: bool,
    pub manual: bool,
    pub correlation: f64,
    pub margin: f64,
    pub variance: f64,
    pub reason: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub id: String,
    pub name: String,
    pub center: [f64; 2],
    pub offset: [f64; 2],
    pub feature_radius: f64,
    pub search_radius: f64,
    pub anchors: Vec<Anchor>,
    pub samples: Vec<Sample>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub target: String,
    pub reference: Time,
    pub position: [f64; 2],
    pub rotation: f64,
    pub scale: [f64; 2],
    pub rotation_enabled: bool,
    pub scale_enabled: bool,
    pub owned_frames: Vec<i64>,
    #[serde(default)]
    pub owned_tracks: Vec<Track>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tracker {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub composition: String,
    pub layer: String,
    pub source: String,
    pub source_fingerprint: String,
    pub source_revision: u64,
    pub source_timing: Option<crate::document::LayerTiming>,
    pub composition_fps: Time,
    pub reference: i64,
    pub first: i64,
    pub last: i64,
    pub full_size: [u32; 2],
    pub analysis_size: [u32; 2],
    pub backend: String,
    pub min_correlation: f64,
    pub min_margin: f64,
    pub points: Vec<Point>,
    pub analyzed_ranges: Vec<[i64; 2]>,
    pub binding: Option<Binding>,
}
pub fn read(doc: &Document) -> Vec<Tracker> {
    doc.extensions
        .get(EXT)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}
pub fn store(doc: &mut Document, trackers: &[Tracker]) -> Result<()> {
    let mut d = doc.clone();
    d.extensions.insert(
        EXT.into(),
        serde_json::to_value(trackers).map_err(|e| fail(e.to_string()))?,
    );
    editor::feature(&mut d, "point-tracking.v1");
    validate(&d)?;
    *doc = d;
    Ok(())
}
fn fail(s: impl AsRef<str>) -> crate::Error {
    error("TRACKING_ERROR", EXT, s.as_ref())
}
pub fn validate(doc: &Document) -> Result<()> {
    let Some(value) = doc.extensions.get(EXT) else {
        return Ok(());
    };
    let list: Vec<Tracker> =
        serde_json::from_value(value.clone()).map_err(|e| fail(e.to_string()))?;
    if list.len() > 16 {
        return Err(fail("At most 16 trackers"));
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut count = 0;
    for t in list {
        if t.version != 1
            || t.backend != "zncc-pyramid-v1"
            || !ids.insert(t.id.clone())
            || t.id.is_empty()
            || t.name.len() > 128
            || t.points.is_empty()
            || t.points.len() > 2
            || t.first < 0
            || t.last < t.first
            || t.last - t.first > 999
            || t.reference < 0
            || t.composition_fps.validated().is_err()
            || t.composition_fps.num <= 0
            || t.analyzed_ranges.len() > 128
            || t.analyzed_ranges.iter().any(|r| r[0] < 0 || r[1] < r[0])
            || t.full_size.iter().any(|n| *n > 16384)
            || t.analysis_size.iter().any(|n| *n > 1920)
            || t.full_size.contains(&0)
            || t.analysis_size.contains(&0)
            || !t.min_correlation.is_finite()
            || !(0.5..=1.).contains(&t.min_correlation)
            || !t.min_margin.is_finite()
            || !(0.0..=1.).contains(&t.min_margin)
        {
            return Err(fail("Invalid tracker/settings"));
        }
        if let Some(b) = &t.binding {
            if b.reference.validated().is_err()
                || b.owned_frames.len() > 1000
                || b.owned_tracks.len() > 6
                || !b
                    .position
                    .iter()
                    .chain(&b.scale)
                    .chain([&b.rotation])
                    .all(|v| v.is_finite())
            {
                return Err(fail("Invalid tracking binding"));
            }
        }
        let mut points = std::collections::BTreeSet::new();
        for p in t.points {
            if !points.insert(p.id)
                || p.name.len() > 128
                || !p
                    .center
                    .iter()
                    .chain(&p.offset)
                    .all(|v| v.is_finite() && v.abs() < 1e7)
                || !(3.0..=512.).contains(&p.feature_radius)
                || !(p.feature_radius..=2048.).contains(&p.search_radius)
                || p.anchors.len() > 1000
            {
                return Err(fail("Invalid point region"));
            }
            let mut frames = std::collections::BTreeSet::new();
            for s in p.samples {
                count += 1;
                if !frames.insert(s.frame)
                    || s.frame < 0
                    || !s
                        .center
                        .iter()
                        .chain(&s.offset)
                        .chain([&s.correlation, &s.margin, &s.variance])
                        .all(|v| v.is_finite())
                    || s.source.full_size != t.full_size
                    || s.source.analysis_size != t.analysis_size
                    || s.source.fingerprint != t.source_fingerprint
                    || s.source.pixel_aspect != 1.
                    || s.source.pts.den <= 0
                    || s.source.requested.den <= 0
                    || s.reason.len() > 256
                {
                    return Err(fail("Invalid measurement"));
                }
            }
            let mut frames = std::collections::BTreeSet::new();
            for a in p.anchors {
                if !frames.insert(a.frame)
                    || a.frame < 0
                    || !a.center.iter().chain(&a.offset).all(|v| v.is_finite())
                {
                    return Err(fail("Invalid correction anchor"));
                }
            }
        }
    }
    if count > 4000 {
        return Err(fail("Tracking sample limit: 4000"));
    }
    Ok(())
}
pub fn source_time(doc: &Document, layer: &str, frame: i64) -> Result<Time> {
    let l = doc
        .composition()
        .layers
        .iter()
        .find(|l| l.id == layer)
        .ok_or_else(|| fail("Source layer missing"))?;
    if crate::footage_time::enabled(l){return Err(fail("Tracking and Roto analysis of time-remapped footage is not supported yet"));}
    let t = evaluate::frame_time(doc.composition(), frame)?;
    let start = l
        .timing
        .as_ref()
        .map_or(Time::new(0, 1).unwrap(), |t| t.start);
    let (a, b) = editor::clip_frames(doc, l);
    if (frame as f64) < a || frame as f64 >= b {
        return Err(fail("Frame outside source layer trim"));
    }
    let local = Time::wide(
        t.num as i128 * start.den as i128 - start.num as i128 * t.den as i128,
        t.den as i128 * start.den as i128,
    )?;
    if local.num < 0 {
        return Err(fail("Negative source time is unsupported"));
    }
    Ok(local)
}
pub fn new(doc: &Document, layer: &str, frame: i64, revision: u64) -> Result<Tracker> {
    let l = doc
        .composition()
        .layers
        .iter()
        .find(|l| l.id == layer)
        .ok_or_else(|| fail("Select a footage layer"))?;
    if l.object_transform.is_some() || l.camera.is_some() {
        return Err(fail("Tracking requires a 2D footage layer"));
    }
    let source = l
        .source
        .as_ref()
        .and_then(|id| doc.assets.iter().find(|a| &a.id == id))
        .ok_or_else(|| fail("Select imported video or image footage"))?;
    let (_, identity) = analysis_decoded_source(
        source,
        source_time(doc, layer, frame)?,
        &AtomicBool::new(false),
    )?;
    let count = read(doc)
        .iter()
        .map(|t| t.id.clone())
        .collect::<std::collections::BTreeSet<_>>();
    let mut n = 1;
    while count.contains(&format!("tracker-{n}")) {
        n += 1;
    }
    let size = identity.full_size;
    let factor = size[0] as f64 / identity.analysis_size[0] as f64;
    let p = Point {
        id: "point-1".into(),
        name: "Point 1".into(),
        center: [size[0] as f64 * 0.5, size[1] as f64 * 0.5],
        offset: [0.; 2],
        feature_radius: 12. * factor,
        search_radius: 48. * factor,
        anchors: vec![],
        samples: vec![],
    };
    let (a, b) = editor::clip_frames(doc, l);
    let start = l.timing.as_ref().map_or(0., |t| t.start.seconds());
    let a = a.max(start * doc.composition().fps.seconds()).max(0.);
    let b = source.duration.map_or(b, |duration| {
        b.min((start + duration) * doc.composition().fps.seconds())
    });
    Ok(Tracker {
        version: 1,
        id: format!("tracker-{n}"),
        name: format!("Tracker {n}"),
        composition: doc.composition().id.clone(),
        layer: layer.into(),
        source: source.id.clone(),
        source_fingerprint: identity.fingerprint,
        source_revision: revision,
        source_timing: l.timing.clone(),
        composition_fps: doc.composition().fps,
        reference: frame,
        first: a.ceil() as i64,
        last: (b.ceil() as i64 - 1).min(a as i64 + 999),
        full_size: size,
        analysis_size: identity.analysis_size,
        backend: "zncc-pyramid-v1".into(),
        min_correlation: 0.8,
        min_margin: 0.025,
        points: vec![p],
        analyzed_ranges: vec![],
        binding: None,
    })
}
fn analysis_dimensions(full: [u32; 2]) -> [u32; 2] {
    let scale = (1920. / full[0] as f64).min(1080. / full[1] as f64).min(1.);
    [
        (full[0] as f64 * scale).round().max(1.) as u32,
        (full[1] as f64 * scale).round().max(1.) as u32,
    ]
}

enum TrackingAnalysisSource {
    Packed(Arc<crate::gpu_media::DecodedRaster>),
    Resident(Arc<crate::gpu_frame::GpuFrame>),
}

fn analysis_decoded_source(
    item: &crate::document::ProjectItem,
    time: Time,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<(TrackingAnalysisSource, media::FrameIdentity)> {
    analysis_decoded_source_with_video_decoder(item, time, cancelled, |path, time, cancel| {
        media::decode_gpu_video_source_with_key_cancelable(path, time, cancel)
    })
}

fn analysis_decoded_source_with_video_decoder(
    item: &crate::document::ProjectItem,
    time: Time,
    cancelled: &std::sync::atomic::AtomicBool,
    decode_video: impl Fn(
        &std::path::Path,
        Time,
        &dyn Fn() -> bool,
    ) -> Result<(media::DecodedVideoFrame, String)>,
) -> Result<(TrackingAnalysisSource, media::FrameIdentity)> {
    let cancel = || cancelled.load(std::sync::atomic::Ordering::Acquire);
    let fingerprint = media::fingerprint_cancelable(item, &cancel)?;
    let path = std::path::Path::new(
        item.path
            .as_deref()
            .ok_or_else(|| fail("File source required"))?,
    );
    let (decoded, pts, full_size, pixel_aspect) = match item.kind.as_str() {
        "video" => {
            let (decoded, key) = decode_video(path, time, &|| {
                cancelled.load(std::sync::atomic::Ordering::Acquire)
            })?;
            let full_size = decoded.full_size;
            let pts = decoded.pts;
            let pixel_aspect = decoded.pixel_aspect;
            let analysis_size = analysis_dimensions(full_size);
            let gpu = crate::gpu_media::upload_video_frame_cached(
                &key,
                &decoded,
                analysis_size[0],
                analysis_size[1],
                pts,
                8,
                false,
                &|| cancelled.load(std::sync::atomic::Ordering::Acquire),
            )?;
            (
                TrackingAnalysisSource::Resident(gpu),
                pts,
                full_size,
                pixel_aspect,
            )
        }
        "image" => {
            let decoded = media::decode_gpu_source_with_key_cancelable(path, &|| {
                cancelled.load(std::sync::atomic::Ordering::Acquire)
            })?
            .0;
            let size = [decoded.width, decoded.height];
            (TrackingAnalysisSource::Packed(decoded), time, size, 1.)
        }
        _ => return Err(fail("Tracking supports decoded video and still images")),
    };
    if full_size.contains(&0)
        || full_size.iter().any(|dimension| *dimension > 16384)
        || !pixel_aspect.is_finite()
        || (pixel_aspect - 1.).abs() > 1e-6
    {
        return Err(fail(
            "Tracking requires square-pixel footage with supported dimensions",
        ));
    }
    let analysis_size = analysis_dimensions(full_size);
    if media::fingerprint_cancelable(item, &cancel)? != fingerprint {
        return Err(fail("Source changed while decoding for tracking"));
    }
    let identity = media::FrameIdentity {
        requested: time,
        pts: pts.validated()?,
        full_size,
        analysis_size,
        pixel_aspect,
        fingerprint,
    };
    Ok((decoded, identity))
}

/// Return the same bounded source decode used by tracking analysis as a
/// resident display frame. Video frames already arrive in the GPU cache;
/// still-image samples cross the explicit decoded-raster upload boundary.
/// The identity is returned with the frame so callers can reject stale or
/// replaced source media before presenting it.
pub fn preview_source_gpu(
    doc: &Document,
    tracker: &Tracker,
    frame: i64,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Result<(
    std::sync::Arc<crate::gpu_frame::GpuFrame>,
    media::FrameIdentity,
)> {
    // Match analysis/bake preflight before deriving source time or decoding. This
    // prevents a stale viewer request from rendering media with changed timing,
    // frame rate, mapping, or source identity.
    validate_source(doc, tracker)?;
    let source = doc
        .assets
        .iter()
        .find(|item| item.id == tracker.source)
        .ok_or_else(|| fail("Tracking source missing"))?;
    let requested = source_time(doc, &tracker.layer, frame)?;
    let (decoded, identity) = analysis_decoded_source(source, requested, cancelled)?;
    if identity.fingerprint != tracker.source_fingerprint
        || identity.full_size != tracker.full_size
        || identity.analysis_size != tracker.analysis_size
    {
        return Err(fail("Tracking source identity changed; reopen the viewer"));
    }
    if cancelled.load(std::sync::atomic::Ordering::Acquire) {
        return Err(fail("Tracking preview cancelled"));
    }
    let gpu = match decoded {
        TrackingAnalysisSource::Resident(frame) => frame,
        TrackingAnalysisSource::Packed(decoded) => crate::gpu_media::upload_decoded_cached(
            &format!(
                "tracking-preview-v1:{}:{}/{}:{}x{}",
                identity.fingerprint,
                identity.pts.num,
                identity.pts.den,
                identity.analysis_size[0],
                identity.analysis_size[1]
            ),
            &decoded,
            identity.analysis_size[0],
            identity.analysis_size[1],
            identity.pts,
            8,
            false,
        )?,
    };
    if cancelled.load(std::sync::atomic::Ordering::Acquire) {
        return Err(fail("Tracking preview cancelled"));
    }
    Ok((gpu, identity))
}

pub fn validate_source(doc: &Document, t: &Tracker) -> Result<()> {
    let l = doc
        .composition()
        .layers
        .iter()
        .find(|l| l.id == t.layer)
        .ok_or_else(|| fail("Tracking layer deleted"))?;
    if doc.composition().id != t.composition
        || l.source.as_deref() != Some(t.source.as_str())
        || l.timing != t.source_timing
        || doc.composition().fps != t.composition_fps
        || l.object_transform.is_some()
        || l.scene_3d
    {
        return Err(fail(
            "Source identity, timing, frame rate or 2D mapping changed; create a new tracker",
        ));
    }
    let item = doc
        .assets
        .iter()
        .find(|a| a.id == t.source)
        .ok_or_else(|| fail("Tracking media missing"))?;
    if media::fingerprint(item)? != t.source_fingerprint {
        return Err(fail("Tracking source media changed; create a new tracker"));
    }
    Ok(())
}
pub fn source_to_analysis(full: [u32; 2], analysis: [u32; 2], point: [f64; 2]) -> [f64; 2] {
    [
        point[0] * analysis[0] as f64 / full[0] as f64,
        point[1] * analysis[1] as f64 / full[1] as f64,
    ]
}
pub fn analyze(
    doc: &Document,
    tracker: &Tracker,
    from: i64,
    to: i64,
    cancel: &AtomicBool,
    mut progress: impl FnMut(i64),
) -> Result<Tracker> {
    validate_source(doc, tracker)?;
    if from < tracker.first || from > tracker.last || to < tracker.first || to > tracker.last {
        return Err(fail("Analysis must stay in the tracker range"));
    }
    let source = doc
        .assets
        .iter()
        .find(|a| a.id == tracker.source)
        .ok_or_else(|| fail("Source item missing"))?;
    if media::fingerprint(source)? != tracker.source_fingerprint {
        return Err(fail("Source changed; create a new tracker"));
    }
    let mut result = tracker.clone();
    let step = if to >= from { 1 } else { -1 };
    for p in &mut result.points {
        p.samples.retain(|s| {
            s.frame == from || s.manual || s.frame < from.min(to) || s.frame > from.max(to)
        });
    }
    let mut completed = from;
    let mut templates: Vec<Template> = vec![None; tracker.points.len()];
    let mut guesses = vec![[0.; 2]; tracker.points.len()];
    for frame in (0..=(to - from).abs()).map(|i| from + i * step) {
        if cancel.load(Ordering::Acquire) {
            return Err(fail("Analysis cancelled; durable results unchanged"));
        }
        let (decoded, identity) =
            analysis_decoded_source(source, source_time(doc, &tracker.layer, frame)?, cancel)?;
        if identity.fingerprint != tracker.source_fingerprint
            || identity.full_size != tracker.full_size
            || identity.analysis_size != tracker.analysis_size
        {
            return Err(fail("Source pipeline changed during analysis"));
        }
        let pyramid = Arc::new(match decoded {
            TrackingAnalysisSource::Packed(decoded) => gpu_tracking::Pyramid::from_decoded(
                &decoded,
                identity.analysis_size[0],
                identity.analysis_size[1],
                3,
            )?,
            TrackingAnalysisSource::Resident(frame) => {
                gpu_tracking::Pyramid::from_frame(&frame, 3)?
            }
        });
        let scale = [
            identity.analysis_size[0] as f64 / tracker.full_size[0] as f64,
            identity.analysis_size[1] as f64 / tracker.full_size[1] as f64,
        ];
        let mut failed = false;
        for (i, p) in result.points.iter_mut().enumerate() {
            let existing_seed = p
                .samples
                .iter()
                .find(|s| s.frame == frame && s.valid)
                .cloned();
            let manual_seed = p.anchors.iter().any(|a| a.frame == frame)
                || existing_seed.as_ref().is_none_or(|s| s.manual);
            let anchor = p
                .anchors
                .iter()
                .find(|a| a.frame == frame)
                .cloned()
                .or_else(|| {
                    (frame == from).then(|| {
                        p.samples
                            .iter()
                            .find(|s| s.frame == frame && s.valid)
                            .map(|s| Anchor {
                                frame,
                                center: s.center,
                                offset: s.offset,
                            })
                            .unwrap_or(Anchor {
                                frame,
                                center: p.center,
                                offset: p.offset,
                            })
                    })
                });
            let sample = if let Some(a) = anchor {
                let center = [a.center[0] * scale[0], a.center[1] * scale[1]];
                let radius = (p.feature_radius * scale[0]).round() as usize;
                let search = (p.search_radius * scale[0]).round() as usize;
                let check = gpu_tracking::track(
                    &pyramid,
                    &pyramid,
                    center,
                    center,
                    radius,
                    search,
                    tracker.min_correlation,
                    tracker.min_margin,
                )?;
                if !check.valid {
                    return Err(fail(format!(
                        "{}: choose an unambiguous textured feature fully inside the source",
                        p.name
                    )));
                }
                templates[i] = Some((pyramid.clone(), center, a.offset));
                guesses[i] = center;
                Sample {
                    frame,
                    source: identity.clone(),
                    center: a.center,
                    offset: a.offset,
                    valid: true,
                    manual: manual_seed,
                    correlation: existing_seed
                        .as_ref()
                        .map_or(check.correlation, |s| s.correlation),
                    margin: existing_seed.as_ref().map_or(check.ambiguity, |s| s.margin),
                    variance: check.variance,
                    reason: if manual_seed {
                        "Manual anchor"
                    } else {
                        "Existing measurement seed"
                    }
                    .into(),
                }
            } else {
                let (reference, seed, offset) = templates[i].as_ref().unwrap();
                let radius = (p.feature_radius * scale[0]).round().clamp(3., 32.) as usize;
                let search = (p.search_radius * scale[0])
                    .round()
                    .clamp(radius as f64, 96.) as usize;
                let mut m = gpu_tracking::track(
                    reference,
                    &pyramid,
                    *seed,
                    guesses[i],
                    radius,
                    search,
                    tracker.min_correlation,
                    tracker.min_margin,
                )?;
                if m.valid {
                    let reverse = gpu_tracking::track(
                        &pyramid,
                        reference,
                        m.position,
                        *seed,
                        radius,
                        search,
                        tracker.min_correlation,
                        0.,
                    )?;
                    let error = ((reverse.position[0] - seed[0]).powi(2)
                        + (reverse.position[1] - seed[1]).powi(2))
                    .sqrt();
                    if !reverse.valid || error > 1.5 {
                        m.valid = false;
                        m.reason = "Forward/backward inconsistency".into();
                    }
                }
                if m.valid {
                    guesses[i] = m.position;
                } else {
                    failed = true;
                }
                Sample {
                    frame,
                    source: identity.clone(),
                    center: [m.position[0] / scale[0], m.position[1] / scale[1]],
                    offset: *offset,
                    valid: m.valid,
                    manual: false,
                    correlation: m.correlation,
                    margin: m.ambiguity,
                    variance: m.variance,
                    reason: m.reason,
                }
            };
            p.samples.retain(|s| s.frame != frame);
            p.samples.push(sample);
            p.samples.sort_by_key(|s| s.frame);
        }
        completed = frame;
        progress(frame);
        if failed {
            break;
        }
    }
    if cancel.load(Ordering::Acquire) || media::fingerprint(source)? != tracker.source_fingerprint {
        return Err(fail("Analysis cancelled or source changed"));
    }
    result
        .analyzed_ranges
        .push([from.min(completed), from.max(completed)]);
    if result.analyzed_ranges.len() > 128 {
        result.analyzed_ranges.remove(0);
    }
    Ok(result)
}
pub fn similarity(reference: [[f64; 2]; 2], current: [[f64; 2]; 2]) -> Result<(f64, f64)> {
    let a = [
        reference[1][0] - reference[0][0],
        reference[1][1] - reference[0][1],
    ];
    let b = [current[1][0] - current[0][0], current[1][1] - current[0][1]];
    let la = a[0].hypot(a[1]);
    let lb = b[0].hypot(b[1]);
    if la < 1. || lb < 1. {
        return Err(fail("Two tracking points are nearly coincident"));
    }
    Ok(((b[1].atan2(b[0]) - a[1].atan2(a[0])).to_degrees(), lb / la))
}
fn similarity_axes(m: parenting::Matrix) -> Result<(f64, f64)> {
    let a = m[0].hypot(m[1]);
    let b = m[2].hypot(m[3]);
    if a < 1e-9
        || (a - b).abs() > 1e-6 * a
        || (m[0] * m[2] + m[1] * m[3]).abs() > 1e-6 * a * b
        || m[0] * m[3] - m[1] * m[2] <= 0.
    {
        return Err(fail(
            "Rotation/scale tracking requires uniform, unsheared 2D parent/source transforms",
        ));
    }
    Ok((m[1].atan2(m[0]).to_degrees(), a))
}
fn world_point(doc: &Document, t: &Tracker, p: &Point, frame: i64) -> Result<[f64; 2]> {
    let s = p
        .samples
        .iter()
        .find(|s| s.frame == frame && s.valid)
        .ok_or_else(|| {
            fail(format!(
                "Missing valid {} measurement at frame {frame}; bake a continuous valid interval",
                p.name
            ))
        })?;
    let l = doc
        .composition()
        .layers
        .iter()
        .find(|l| l.id == t.layer)
        .ok_or_else(|| fail("Source layer deleted"))?;
    let time = evaluate::frame_time(doc.composition(), frame)?;
    let m = parenting::world(doc, l, time)?;
    if t.points.len() == 2 {
        similarity_axes(m)?;
    }
    Ok(parenting::point(
        m,
        [
            (s.center[0] + s.offset[0]) * l.size[0] / t.full_size[0] as f64,
            (s.center[1] + s.offset[1]) * l.size[1] / t.full_size[1] as f64,
        ],
    ))
}
pub fn bake(
    doc: &Document,
    tracker_id: &str,
    target: Option<&str>,
    rotation: bool,
    scale: bool,
    replace: bool,
) -> Result<Document> {
    let mut d = doc.clone();
    let mut trackers = read(&d);
    let t = trackers
        .iter_mut()
        .find(|t| t.id == tracker_id)
        .ok_or_else(|| fail("Tracker missing"))?;
    validate_source(&d, t)?;
    if (rotation || scale) && t.points.len() != 2 {
        return Err(fail("Rotation/scale requires two measured points"));
    }
    let ref_time = evaluate::frame_time(d.composition(), t.reference)?;
    let ref0 = world_point(&d, t, &t.points[0], t.reference)?;
    let target = if let Some(id) = target {
        id.to_string()
    } else if let Some(b) = &t.binding {
        b.target.clone()
    } else {
        let mut l = editor::blank().composition().layers[0].clone();
        l.id = editor::unique_layer_id(&d);
        l.name = format!("{} · Tracking Null", t.name);
        l.kind = "null".into();
        l.source = None;
        l.tracks.clear();
        l.effects.clear();
        l.shape = None;
        l.masks.clear();
        l.timing = None;
        l.visible = false;
        l.position = ref0;
        l.size = [16., 16.];
        l.transform = Default::default();
        let id = l.id.clone();
        d.composition_mut().layer_order.push(id.clone());
        d.composition_mut().layers.push(l);
        editor::feature(&mut d, "null-items.v1");
        editor::materialize_sources(&mut d)?;
        id
    };
    if target == t.layer {
        return Err(fail("Choose a target other than the source layer"));
    }
    let layer = d
        .composition()
        .layers
        .iter()
        .find(|l| l.id == target)
        .ok_or_else(|| fail("Target missing"))?
        .clone();
    if layer.object_transform.is_some() || layer.camera.is_some() {
        return Err(fail("Target must be a 2D layer"));
    }
    let channels = |p: &str| {
        p.starts_with("position")
            || (rotation && p == "rotation")
            || (scale && p.starts_with("scale"))
    };
    let owned = t.binding.as_ref().is_some_and(|b| b.target == target);
    if !replace && !owned && layer.tracks.iter().any(|tr| channels(&tr.property)) {
        return Err(fail(
            "Target has animation. Choose a new helper or explicitly enable Replace existing animation",
        ));
    }
    if owned && !replace {
        let previous = t.binding.as_ref().unwrap();
        let actual: Vec<_> = layer
            .tracks
            .iter()
            .filter(|tr| channels(&tr.property))
            .cloned()
            .collect();
        let expected: Vec<_> = previous
            .owned_tracks
            .iter()
            .filter(|tr| channels(&tr.property))
            .cloned()
            .collect();
        if actual != expected {
            return Err(fail(
                "Target animation changed after baking; explicitly choose Replace existing animation to overwrite it",
            ));
        }
        if previous.reference != ref_time {
            return Err(fail(
                "Reference changed after baking; use a new tracker/target to preserve its reference pose",
            ));
        }
    }
    let mut binding = if owned {
        t.binding.clone().unwrap()
    } else {
        let tr = evaluate::transform(&layer, ref_time)?;
        Binding {
            target: target.clone(),
            reference: ref_time,
            position: evaluate::layer_values(&layer, ref_time)?.0,
            rotation: tr.rotation,
            scale: tr.scale,
            rotation_enabled: rotation,
            scale_enabled: scale,
            owned_frames: vec![],
            owned_tracks: vec![],
        }
    };
    let parent_ref = parenting::correction(&d, &layer, binding.reference)?;
    let pose = parenting::point(parent_ref, binding.position);
    let (ref_angle, ref_scale) = if rotation || scale {
        similarity_axes(parent_ref)?
    } else {
        (0., 1.)
    };
    let ref1 = if t.points.len() == 2 {
        world_point(&d, t, &t.points[1], t.reference)?
    } else {
        ref0
    };
    let mut tracks = vec![Track {
        property: "position".into(),
        interpolation: "linear".into(),
        keys: vec![],
    }];
    if rotation {
        tracks.push(Track {
            property: "rotation".into(),
            interpolation: "linear".into(),
            keys: vec![],
        });
    }
    if scale {
        tracks.push(Track {
            property: "scale".into(),
            interpolation: "linear".into(),
            keys: vec![],
        });
    }
    let mut previous = 0.;
    for frame in t.first..=t.last {
        let time = evaluate::frame_time(d.composition(), frame)?;
        let p0 = world_point(&d, t, &t.points[0], frame)?;
        let (mut angle, ratio) = if t.points.len() == 2 {
            similarity([ref0, ref1], [p0, world_point(&d, t, &t.points[1], frame)?])?
        } else {
            (0., 1.)
        };
        while angle - previous > 180. {
            angle -= 360.;
        }
        while angle - previous < -180. {
            angle += 360.;
        }
        previous = angle;
        let effective_angle = if rotation { angle } else { 0. };
        let effective_scale = if scale { ratio } else { 1. };
        let (s, c) = effective_angle.to_radians().sin_cos();
        let diff = [pose[0] - ref0[0], pose[1] - ref0[1]];
        let wanted = [
            p0[0] + effective_scale * (c * diff[0] - s * diff[1]),
            p0[1] + effective_scale * (s * diff[0] + c * diff[1]),
        ];
        let parent = parenting::correction(&d, &layer, time)?;
        let (pa, ps) = if rotation || scale {
            similarity_axes(parent)?
        } else {
            (0., 1.)
        };
        let position = parenting::point(parenting::inverse(parent)?, wanted);
        for tr in &mut tracks {
            let value = match tr.property.as_str() {
                "position" => serde_json::json!(position),
                "rotation" => serde_json::json!(binding.rotation + angle + ref_angle - pa),
                _ => serde_json::json!([
                    binding.scale[0] * ratio * ref_scale / ps,
                    binding.scale[1] * ratio * ref_scale / ps
                ]),
            };
            tr.keys.push(Key {
                time,
                value,
                tangents: None,
            });
        }
    }
    let l = d
        .composition_mut()
        .layers
        .iter_mut()
        .find(|l| l.id == target)
        .unwrap();
    crate::channels::split(l, "position")?;
    if scale {
        crate::channels::split(l, "scale")?;
    }
    let mut generated = l.clone();
    generated.tracks = tracks;
    crate::channels::split(&mut generated, "position")?;
    if scale {
        crate::channels::split(&mut generated, "scale")?;
    }
    let mut tracks = generated.tracks;
    for tr in &mut tracks {
        if let Some(old) = l.tracks.iter().find(|o| o.property == tr.property) {
            tr.interpolation = old.interpolation.clone();
            tr.keys.extend(
                old.keys
                    .iter()
                    .filter(|k| {
                        k.time
                            .compare(evaluate::frame_time(doc.composition(), t.first).unwrap())
                            .is_lt()
                            || k.time
                                .compare(evaluate::frame_time(doc.composition(), t.last).unwrap())
                                .is_gt()
                    })
                    .cloned(),
            );
            tr.keys.sort_by(|a, b| a.time.compare(b.time));
        }
    }
    l.tracks.retain(|tr| !channels(&tr.property));
    l.tracks.extend(tracks);
    binding.rotation_enabled = rotation;
    binding.scale_enabled = scale;
    binding.owned_frames = (t.first..=t.last).collect();
    binding.owned_tracks = l
        .tracks
        .iter()
        .filter(|tr| channels(&tr.property))
        .cloned()
        .collect();
    editor::feature(&mut d, "separate-dimensions.v1");
    t.binding = Some(binding);
    store(&mut d, &trackers)?;
    d.validate()?;
    Ok(d)
}

#[cfg(test)]
mod source_viewer_preflight_tests {
    use super::*;

    fn fixture() -> (Document, Tracker) {
        let mut doc = editor::blank();
        let layer = doc.composition().layers[0].clone();
        let source = "tracking-preflight-source".to_string();
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        let item = crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.display().to_string()),
            duration: Some(10.0),
            id: source.clone(),
            name: "Tracking preflight source".into(),
            kind: "video".into(),
            size: [960.0, 540.0],
            color_linear: [0.0; 4],
        };
        doc.assets.push(item);
        let composition_id = doc.composition().id.clone();
        let fps = doc.composition().fps;
        let source_timing = {
            let target = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|candidate| candidate.id == layer.id)
                .unwrap();
            target.kind = "video".into();
            target.source = Some(source.clone());
            target.size = [960.0, 540.0];
            target.timing.clone()
        };
        let fingerprint =
            media::fingerprint(doc.assets.iter().find(|item| item.id == source).unwrap()).unwrap();
        let tracker = Tracker {
            version: 1,
            id: "tracker-preflight".into(),
            name: "Preflight".into(),
            composition: composition_id,
            layer: layer.id,
            source,
            source_fingerprint: fingerprint,
            source_revision: 1,
            source_timing,
            composition_fps: fps,
            reference: 0,
            first: 0,
            last: 1,
            full_size: [960, 540],
            analysis_size: [960, 540],
            backend: "gpu".into(),
            min_correlation: 0.0,
            min_margin: 0.0,
            points: vec![],
            analyzed_ranges: vec![],
            binding: None,
        };
        (doc, tracker)
    }

    #[test]
    fn preview_runs_canonical_source_validation_before_decode_or_gpu_access() {
        let (doc, mut tracker) = fixture();
        tracker.composition_fps = Time::new(23, 1).unwrap();
        let error = preview_source_gpu(&doc, &tracker, 0, &AtomicBool::new(false))
            .err()
            .expect("changed fps must fail before source decode");
        assert!(error.to_string().contains("frame rate"));
    }

    #[test]
    fn canonical_preflight_rejects_stale_timing_source_and_3d_mapping() {
        let (doc, tracker) = fixture();

        let mut changed_timing = doc.clone();
        changed_timing.composition_mut().layers[0].timing = Some(crate::document::LayerTiming {
            start: Time::new(1, 1).unwrap(),
            in_point: Time::new(0, 1).unwrap(),
            out_point: Time::new(10, 1).unwrap(),
        });
        assert!(validate_source(&changed_timing, &tracker).is_err());

        let mut changed_source = doc.clone();
        changed_source.composition_mut().layers[0].source = Some("replacement".into());
        assert!(validate_source(&changed_source, &tracker).is_err());

        let mut changed_mapping = doc;
        changed_mapping.composition_mut().layers[0].scene_3d = true;
        assert!(validate_source(&changed_mapping, &tracker).is_err());
    }
}

#[cfg(test)]
mod forced_gpu_video_source_tests {
    use super::*;

    #[test]
    #[ignore = "requires host Metal GPU and FFmpeg; forces raw fallback through the tracking caller"]
    fn tracking_video_source_preserves_forced_fallback_identity_and_pixels() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        let requested = Time::new(19, 12).unwrap();
        let item = crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.display().to_string()),
            duration: None,
            id: "tracking-forced-video".into(),
            name: "Tracking forced video".into(),
            kind: "video".into(),
            size: [960.0, 540.0],
            color_linear: [0.0; 4],
        };
        let cancel = AtomicBool::new(false);
        let (decoded, identity) = analysis_decoded_source_with_video_decoder(
            &item,
            requested,
            &cancel,
            media::decode_gpu_video_source_forced_ffmpeg_test,
        )
        .unwrap();
        assert_eq!(identity.requested, requested);
        assert_eq!(identity.fingerprint, media::fingerprint(&item).unwrap());
        assert_eq!(identity.full_size, [960, 540]);
        assert_eq!(identity.analysis_size, [960, 540]);
        assert!(identity.pts.num >= 0 && identity.pts.den > 0);
        let TrackingAnalysisSource::Resident(frame) = decoded else {
            panic!("video tracking must use a resident GPU frame");
        };
        assert_eq!([frame.width(), frame.height()], identity.analysis_size);
        let pixels = frame.readback_image().unwrap();
        let distinct = pixels
            .pixels
            .iter()
            .map(|pixel| [pixel[0].to_bits(), pixel[1].to_bits(), pixel[2].to_bits()])
            .collect::<std::collections::HashSet<_>>();
        assert!(
            distinct.len() >= 8,
            "tracking returned only {} distinct colors",
            distinct.len()
        );
        assert!(analysis_decoded_source_with_video_decoder(
            &item,
            requested,
            &AtomicBool::new(true),
            media::decode_gpu_video_source_forced_ffmpeg_test,
        )
        .is_err());
    }
}

#[cfg(test)]
mod transparent_still_gpu_display_tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    struct FixturePng(std::path::PathBuf);

    impl Drop for FixturePng {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn fixture() -> (FixturePng, Document, Tracker, Vec<[u8; 4]>) {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "aetherflow-tracking-alpha-{}-{unique}.png",
            std::process::id()
        ));
        let pixels = vec![
            [200, 100, 40, 0],
            [200, 100, 40, 64],
            [20, 180, 240, 128],
            [17, 99, 201, 255],
        ];
        let rgba = pixels
            .iter()
            .flat_map(|pixel| pixel.iter().copied())
            .collect();
        image::RgbaImage::from_raw(2, 2, rgba)
            .unwrap()
            .save_with_format(&path, image::ImageFormat::Png)
            .unwrap();

        let mut doc = editor::blank();
        let layer_id = doc.composition().layers[0].id.clone();
        let source_id = "transparent-still-source".to_string();
        let item = crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.display().to_string()),
            duration: Some(1.0),
            id: source_id.clone(),
            name: "Transparent still display fixture".into(),
            kind: "image".into(),
            size: [2.0, 2.0],
            color_linear: [0.0; 4],
        };
        doc.assets.push(item);
        let (composition_id, fps) = {
            let composition = doc.composition();
            (composition.id.clone(), composition.fps)
        };
        let source_timing = {
            let layer = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|candidate| candidate.id == layer_id)
                .unwrap();
            layer.kind = "image".into();
            layer.source = Some(source_id.clone());
            layer.size = [2.0, 2.0];
            layer.timing.clone()
        };
        let source = doc.assets.iter().find(|item| item.id == source_id).unwrap();
        let tracker = Tracker {
            version: 1,
            id: "tracker-transparent-still".into(),
            name: "Transparent still".into(),
            composition: composition_id,
            layer: layer_id,
            source: source_id,
            source_fingerprint: media::fingerprint(source).unwrap(),
            source_revision: 7,
            source_timing,
            composition_fps: fps,
            reference: 0,
            first: 0,
            last: 1,
            full_size: [2, 2],
            analysis_size: [2, 2],
            backend: "gpu".into(),
            min_correlation: 0.0,
            min_margin: 0.0,
            points: vec![],
            analyzed_ranges: vec![],
            binding: None,
        };
        (FixturePng(path), doc, tracker, pixels)
    }

    fn read_rgba8(
        display: &crate::gpu_display::GpuDisplayTexture,
        frame: &crate::gpu_frame::GpuFrame,
    ) -> Vec<[u8; 4]> {
        let context = frame.context();
        let row_pitch = display.width().checked_mul(4).unwrap().div_ceil(256) * 256;
        let size = u64::from(row_pitch) * u64::from(display.height());
        let buffer = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Tracking alpha display oracle readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: display.texture(),
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row_pitch),
                    rows_per_image: Some(display.height()),
                },
            },
            wgpu::Extent3d {
                width: display.width(),
                height: display.height(),
                depth_or_array_layers: 1,
            },
        );
        let submission = context.queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(10)),
            })
            .unwrap();
        receiver.recv().unwrap().unwrap();
        let mapped = buffer.slice(..).get_mapped_range().unwrap();
        let mut pixels = Vec::with_capacity((display.width() * display.height()) as usize);
        for y in 0..display.height() {
            for x in 0..display.width() {
                let offset = (y * row_pitch + x * 4) as usize;
                pixels.push(mapped[offset..offset + 4].try_into().unwrap());
            }
        }
        drop(mapped);
        buffer.unmap();
        pixels
    }

    fn expected_gamma_premultiplied(source: [u8; 4]) -> [u8; 4] {
        // The source PNG is sRGB. The GPU upload decodes its color to linear
        // and premultiplies there; the alpha-preserving display pass then
        // unpremultiplies, sRGB-encodes, and premultiplies for egui. Thus the
        // displayed encoded channel is source_sRGB * alpha, quantized once.
        let alpha = u32::from(source[3]);
        let round_channel = |channel: u8| ((u32::from(channel) * alpha + 127) / 255) as u8;
        [
            round_channel(source[0]),
            round_channel(source[1]),
            round_channel(source[2]),
            source[3],
        ]
    }

    #[test]
    #[ignore = "authorized native GPU oracle: still decode through tracking and display through GPU"]
    fn transparent_still_tracking_preview_keeps_identity_and_gpu_alpha_display() {
        let _guard = media::media_cache_test_guard();
        let (fixture_png, doc, tracker, source_pixels) = fixture();
        let source_path = &fixture_png.0;
        let original_bytes = std::fs::read(source_path).unwrap();
        let original_doc = serde_json::to_vec(&doc).unwrap();

        media::reset_gpu_media_source_counters();
        media::reset_cpu_image_raster_pixel_counters();
        crate::render::reset_cpu_pixel_path_counters();
        crate::plugin_api::reset_cpu_effect_worker_stats();
        let requested = Time::new(0, 24).unwrap();
        let (source, identity) =
            preview_source_gpu(&doc, &tracker, 0, &AtomicBool::new(false)).unwrap();
        assert_eq!(identity.requested, requested);
        assert_eq!(identity.pts, requested);
        assert_eq!(identity.fingerprint, tracker.source_fingerprint);
        assert_eq!(identity.full_size, [2, 2]);
        assert_eq!(identity.analysis_size, [2, 2]);
        assert_eq!(identity.pixel_aspect, 1.0);
        assert_eq!([source.width(), source.height()], [2, 2]);

        let display = crate::gpu_display::prepare_canvas_sized(&source, 2, 2, &|| false).unwrap();
        assert_eq!([display.width(), display.height()], [2, 2]);
        assert_eq!(
            display.texture().format(),
            wgpu::TextureFormat::Rgba8UnormSrgb
        );
        let actual = read_rgba8(&display, &source);
        let expected = source_pixels
            .iter()
            .copied()
            .map(expected_gamma_premultiplied)
            .collect::<Vec<_>>();
        assert_eq!(
            actual, expected,
            "display bytes are gamma-encoded premultiplied RGBA8"
        );
        assert_eq!(actual[0], [0, 0, 0, 0], "transparent RGB must be hidden");

        let counters = media::gpu_media_source_counters();
        assert_eq!(counters.video_decode_calls, 0);
        assert_eq!(counters.decoded_image_bytes, 16);
        assert!(counters.image_decode_cache_misses >= 1);
        assert_eq!(media::cpu_image_raster_pixel_counters(), Default::default());
        assert_eq!(crate::render::cpu_pixel_path_counters(), Default::default());
        assert_eq!(
            crate::plugin_api::cpu_effect_worker_stats().successful_starts,
            0
        );
        assert_eq!(std::fs::read(source_path).unwrap(), original_bytes);
        assert_eq!(serde_json::to_vec(&doc).unwrap(), original_doc);

        let completed_counters = media::gpu_media_source_counters();
        let cancelled = AtomicBool::new(true);
        assert!(preview_source_gpu(&doc, &tracker, 0, &cancelled).is_err());
        assert_eq!(media::gpu_media_source_counters(), completed_counters);
        assert_eq!(std::fs::read(source_path).unwrap(), original_bytes);
        assert_eq!(serde_json::to_vec(&doc).unwrap(), original_doc);
        assert_eq!(crate::render::cpu_pixel_path_counters(), Default::default());
    }
}
