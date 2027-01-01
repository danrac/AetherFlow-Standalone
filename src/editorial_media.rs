//! Explicit editorial relationships between existing project media assets.
//! These links are metadata. They do not change any layer's source or authorize
//! replacing it, exporting media, or conforming a cut.

use crate::document::{Document, ProjectItem};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

pub const EXTENSION: &str = "org.aetherflow.editorial-media.proxy-original.v1";
// Project media expose container duration but not a reliable common timecode
// or frame rate. This modest allowance covers ordinary container rounding.
// Duration agreement alone cannot establish frame alignment.
const MAX_DURATION_DELTA_SECONDS: f64 = 0.050;
const MAX_LINKS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OriginalAvailability {
    /// An absolute path resolves to a regular file. Contents are unverified.
    LocalFile,
    MissingAsset,
    UnavailablePath,
    Incompatible,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyStatus {
    pub original_id: String,
    pub availability: OriginalAvailability,
}

fn links(doc: &Document) -> Result<BTreeMap<String, String>, String> {
    let Some(value) = doc.extensions.get(EXTENSION) else {
        return Ok(BTreeMap::new());
    };
    let links: BTreeMap<String, String> =
        serde_json::from_value(value.clone()).map_err(|_| "Invalid proxy link metadata")?;
    if links.len() > MAX_LINKS {
        return Err("Proxy link metadata exceeds the project asset limit".into());
    }
    Ok(links)
}

fn asset<'a>(doc: &'a Document, id: &str) -> Option<&'a ProjectItem> {
    doc.assets.iter().find(|asset| asset.id == id)
}

fn compatible(proxy: &ProjectItem, original: &ProjectItem) -> bool {
    if proxy.id == original.id
        || !matches!(proxy.kind.as_str(), "audio" | "video")
        || proxy.kind != original.kind
    {
        return false;
    }
    match (proxy.duration, original.duration) {
        (Some(a), Some(b)) => {
            a.is_finite()
                && b.is_finite()
                && a > 0.
                && b > 0.
                && (a - b).abs() <= MAX_DURATION_DELTA_SECONDS
        }
        _ => false,
    }
}

fn flat_link(links: &BTreeMap<String, String>, proxy_id: &str, original_id: &str) -> bool {
    proxy_id != original_id
        && !links.contains_key(original_id)
        && !links.values().any(|id| id == proxy_id)
}

fn store(doc: &mut Document, links: &BTreeMap<String, String>) -> Result<(), String> {
    if links.is_empty() {
        doc.extensions.remove(EXTENSION);
    } else {
        let encoded = serde_json::to_value(links).map_err(|e| e.to_string())?;
        doc.extensions.insert(EXTENSION.into(), encoded);
    }
    Ok(())
}

/// Record an operator-selected relationship in a mutable project draft. The
/// caller commits the draft through the usual validated transaction.
pub fn set_proxy_original(
    doc: &mut Document,
    proxy_id: &str,
    original_id: &str,
) -> Result<(), String> {
    let proxy = asset(doc, proxy_id).ok_or("Proxy asset is missing")?;
    let original = asset(doc, original_id).ok_or("Original asset is missing")?;
    if !compatible(proxy, original) {
        return Err(
            "Choose distinct audio or video assets of the same kind with known durations within 50 ms"
                .into(),
        );
    }
    let mut links = links(doc)?;
    if !flat_link(&links, proxy_id, original_id) {
        return Err("A proxy link cannot be chained through another proxy".into());
    }
    if links.len() == MAX_LINKS && !links.contains_key(proxy_id) {
        return Err("The project has reached its proxy link limit".into());
    }
    if links.get(proxy_id).is_some_and(|id| id == original_id) {
        return Ok(());
    }
    let mut verified = receipts(doc)?;
    verified.remove(proxy_id);
    links.insert(proxy_id.into(), original_id.into());
    store(doc, &links)?;
    write_receipts(doc, verified)
}

/// Clear the explicit relationship, including a stale link to a removed asset.
pub fn clear_proxy_original(doc: &mut Document, proxy_id: &str) -> Result<bool, String> {
    let mut links = links(doc)?;
    if links.remove(proxy_id).is_none() {
        return Ok(false);
    }
    let mut verified = receipts(doc)?;
    verified.remove(proxy_id);
    store(doc, &links)?;
    write_receipts(doc, verified)?;
    Ok(true)
}

/// Inspect the declared original and check its local file metadata. No media
/// contents are read. An unavailable original never substitutes another asset.
pub fn inspect_proxy(doc: &Document, proxy_id: &str) -> Result<Option<ProxyStatus>, String> {
    let links = links(doc)?;
    let Some(original_id) = links.get(proxy_id) else {
        return Ok(None);
    };
    let availability = match (asset(doc, proxy_id), asset(doc, original_id)) {
        (_, None) => OriginalAvailability::MissingAsset,
        (Some(proxy), Some(original))
            if compatible(proxy, original) && flat_link(&links, proxy_id, original_id) =>
        {
            let local = original
                .path
                .as_deref()
                .map(Path::new)
                .is_some_and(|p| p.is_absolute() && p.is_file());
            if local {
                OriginalAvailability::LocalFile
            } else {
                OriginalAvailability::UnavailablePath
            }
        }
        _ => OriginalAvailability::Incompatible,
    };
    Ok(Some(ProxyStatus {
        original_id: original_id.clone(),
        availability,
    }))
}

const VERIFICATION: &str = "org.aetherflow.editorial-media.verified-original.v1";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    original_id: String,
    proxy_sha256: String,
    original_sha256: String,
}

fn receipts(doc: &Document) -> Result<BTreeMap<String, Receipt>, String> {
    let Some(value) = doc.extensions.get(VERIFICATION) else {
        return Ok(BTreeMap::new());
    };
    let result: BTreeMap<String, Receipt> = serde_json::from_value(value.clone())
        .map_err(|_| "Invalid original verification metadata")?;
    if result.len() > MAX_LINKS {
        return Err("Too many original verification records".into());
    }
    Ok(result)
}

fn write_receipts(doc: &mut Document, entries: BTreeMap<String, Receipt>) -> Result<(), String> {
    if entries.is_empty() {
        doc.extensions.remove(VERIFICATION);
    } else {
        let value = serde_json::to_value(entries).map_err(|e| e.to_string())?;
        doc.extensions.insert(VERIFICATION.into(), value);
    }
    Ok(())
}

#[derive(Clone, Debug)]
struct SourceStamp {
    bound: PathBuf,
    canonical: PathBuf,
    identity: String,
}

impl SourceStamp {
    fn read(item: &ProjectItem) -> Result<Self, String> {
        Self::read_path(Path::new(
            item.path.as_deref().ok_or("Media has no linked file")?,
        ))
    }

    fn read_path(path: &Path) -> Result<Self, String> {
        let bound = path.to_path_buf();
        if !bound.is_absolute() {
            return Err("Relink media to an absolute local file".into());
        }
        let canonical = bound.canonicalize().map_err(|e| e.to_string())?;
        let metadata = canonical.metadata().map_err(|e| e.to_string())?;
        if !metadata.is_file() || !(1..=64 * 1024 * 1024 * 1024).contains(&metadata.len()) {
            return Err(
                "Original verification needs a nonempty regular media file up to 64 GiB".into(),
            );
        }
        let identity = crate::media::gpu_source_cache_key(&canonical).map_err(|e| e.to_string())?;
        Ok(Self {
            bound,
            canonical,
            identity,
        })
    }

    fn check(&self) -> Result<(), String> {
        if self.bound.canonicalize().map_err(|e| e.to_string())? != self.canonical
            || crate::media::gpu_source_cache_key(&self.canonical).map_err(|e| e.to_string())?
                != self.identity
        {
            return Err(
                "A verified media file changed. Verify originals again before delivery.".into(),
            );
        }
        Ok(())
    }
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrackSpan {
    start: crate::document::Time,
    duration: crate::document::Time,
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Probe {
    duration: f64,
    audio: bool,
    video: bool,
    fps: Option<f64>,
    video_spans: Option<Vec<TrackSpan>>,
    audio_spans: Option<Vec<TrackSpan>>,
}

fn cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        return Err("Original verification cancelled".into());
    }
    Ok(())
}

fn probe(stamp: &SourceStamp, cancel: &AtomicBool) -> Result<Probe, String> {
    cancelled(cancel)?;
    stamp.check()?;
    let path = stamp
        .canonical
        .to_str()
        .ok_or("Media path must be UTF-8 for the native probe")?;
    let response =
        crate::media::run_helper(&["probe".into(), path.into()]).map_err(|e| e.to_string())?;
    cancelled(cancel)?;
    stamp.check()?;
    if response.len() > 16 * 1024 {
        return Err("Unexpected native media probe response size".into());
    }
    serde_json::from_slice(&response).map_err(|e| format!("Invalid native probe: {e}"))
}

/// Evidence for a particular linked picture range verified by the native media probe.
/// Recheck it against the current project binding before committing a cutaway.
pub struct VerifiedPictureRange {
    item_id: String,
    stamp: SourceStamp,
}

impl VerifiedPictureRange {
    pub fn recheck(&self, item: &ProjectItem) -> Result<(), String> {
        if item.id != self.item_id
            || item.kind != "video"
            || item.path.as_deref().map(std::path::Path::new) != Some(self.stamp.bound.as_path())
        {
            return Err("The verified cutaway has been relinked. Prepare it again.".into());
        }
        self.stamp.check().map_err(|_| {
            "The verified cutaway file changed or became unavailable. Prepare it again.".into()
        })
    }
}

pub fn verify_picture_range(
    item: &ProjectItem,
    start: crate::document::Time,
    end: crate::document::Time,
    cancel: &AtomicBool,
) -> Result<VerifiedPictureRange, String> {
    let start = start.validated().map_err(|e| e.to_string())?;
    let end = end.validated().map_err(|e| e.to_string())?;
    if item.kind != "video" || start.num < 0 || !start.compare(end).is_lt() {
        return Err("Choose a linked video clip and a positive source interval.".into());
    }
    let stamp = SourceStamp::read(item)?;
    let result = probe(&stamp, cancel)?;
    let Some([span]) = result.video_spans.as_deref() else {
        return Err("A cutaway needs one video track with verified native track timing.".into());
    };
    let track_start = span.start.validated().map_err(|e| e.to_string())?;
    let track_duration = span.duration.validated().map_err(|e| e.to_string())?;
    let track_end =
        crate::evaluate::add_time(track_start, track_duration).map_err(|e| e.to_string())?;
    if !result.video
        || track_duration.num <= 0
        || start.compare(track_start).is_lt()
        || end.compare(track_end).is_gt()
        || !result.duration.is_finite()
        || end.seconds() > result.duration
        || item
            .duration
            .is_none_or(|duration| !duration.is_finite() || end.seconds() > duration)
    {
        return Err(
            "The requested cutaway exceeds the linked picture range. Choose another source offset or a shorter span.".into(),
        );
    }
    Ok(VerifiedPictureRange {
        item_id: item.id.clone(),
        stamp,
    })
}

/// Time-bound evidence that the linked source measured below the quiet-edge
/// threshold on all channels. A quiet reading does not identify speech.
pub struct VerifiedQuietAudioRange {
    item_id: String,
    kind: String,
    stamp: SourceStamp,
    peak: f64,
}

impl VerifiedQuietAudioRange {
    pub fn peak(&self) -> f64 {
        self.peak
    }

    pub fn recheck(&self, item: &ProjectItem) -> Result<(), String> {
        if item.id != self.item_id
            || item.kind != self.kind
            || item.path.as_deref().map(std::path::Path::new) != Some(self.stamp.bound.as_path())
        {
            return Err(
                "The verified sound source has been relinked. Check the join again.".into(),
            );
        }
        self.stamp.check().map_err(|_| {
            "The verified sound source changed or became unavailable. Check the join again.".into()
        })
    }
}

pub fn verify_quiet_audio_range(
    item: &ProjectItem,
    start: crate::document::Time,
    end: crate::document::Time,
    cancel: &AtomicBool,
) -> Result<VerifiedQuietAudioRange, String> {
    let start = start.validated().map_err(|error| error.to_string())?;
    let end = end.validated().map_err(|error| error.to_string())?;
    let length = crate::evaluate::subtract_time(end, start).map_err(|error| error.to_string())?;
    if !matches!(item.kind.as_str(), "audio" | "video")
        || start.num < 0
        || length.num <= 0
        || length.seconds() > 2.
        || end.seconds() > 86_400.
        || i32::try_from(start.den).is_err()
        || i32::try_from(end.den).is_err()
        || item
            .duration
            .is_none_or(|duration| !duration.is_finite() || end.seconds() > duration)
    {
        return Err("Choose a linked audio interval of at most two seconds.".into());
    }
    let stamp = SourceStamp::read(item)?;
    let report = probe(&stamp, cancel)?;
    let Some([span]) = report.audio_spans.as_deref() else {
        return Err("Join checks need one audio track with verified native timing.".into());
    };
    let track_start = span.start.validated().map_err(|error| error.to_string())?;
    let track_duration = span
        .duration
        .validated()
        .map_err(|error| error.to_string())?;
    let track_end = crate::evaluate::add_time(track_start, track_duration)
        .map_err(|error| error.to_string())?;
    if !report.audio
        || track_duration.num <= 0
        || !report.duration.is_finite()
        || start.compare(track_start).is_lt()
        || end.compare(track_end).is_gt()
        || end.seconds() > report.duration
    {
        return Err("The source audio track does not cover the requested join.".into());
    }

    cancelled(cancel)?;
    stamp.check()?;
    let path = stamp
        .canonical
        .to_str()
        .ok_or("Audio path must be UTF-8 for the native helper")?;
    let data = crate::media::run_helper(&[
        "quiet-audio-range".into(),
        path.into(),
        start.num.to_string(),
        start.den.to_string(),
        end.num.to_string(),
        end.den.to_string(),
    ])
    .map_err(|error| error.to_string())?;
    cancelled(cancel)?;
    stamp.check()?;
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Measurement {
        peak: f64,
        frames: u32,
        channels: u32,
        sample_rate: u32,
    }
    if data.len() > 1024 {
        return Err("Unexpected audio measurement response size.".into());
    }
    let result: Measurement = serde_json::from_slice(&data).map_err(|error| error.to_string())?;
    let expected = length.seconds() * f64::from(result.sample_rate);
    if !result.peak.is_finite()
        || result.peak < 0.
        || !(1..=16).contains(&result.channels)
        || !(8_000..=192_000).contains(&result.sample_rate)
        || f64::from(result.frames) < expected.floor().max(1.)
        || f64::from(result.frames) > expected.ceil() + 1.
    {
        return Err("The native helper did not verify the complete source audio interval.".into());
    }
    if result.peak >= 0.004 {
        return Err(format!(
            "The source edge reaches {:.1} dBFS. Keep the hard join or choose another quiet handle.",
            20. * result.peak.log10(),
        ));
    }
    Ok(VerifiedQuietAudioRange {
        item_id: item.id.clone(),
        kind: item.kind.clone(),
        stamp,
        peak: result.peak,
    })
}

fn matched_probe(
    proxy: &ProjectItem,
    original: &ProjectItem,
    a: &Probe,
    b: &Probe,
) -> Result<(), String> {
    let duration_matches = |item: &ProjectItem, probe: &Probe| {
        (0.001..=86_400.).contains(&probe.duration)
            && item
                .duration
                .is_some_and(|d| (d - probe.duration).abs() <= MAX_DURATION_DELTA_SECONDS)
    };
    let rates_match = if a.video {
        a.fps
            .zip(b.fps)
            .is_some_and(|(x, y)| x > 0. && (x - y).abs() < 0.001)
    } else {
        a.audio
    };
    if !duration_matches(proxy, a)
        || !duration_matches(original, b)
        || (a.duration - b.duration).abs() > MAX_DURATION_DELTA_SECONDS
        || a.audio != b.audio
        || a.video != b.video
        || a.video != (proxy.kind == "video")
        || !rates_match
    {
        return Err("The native tracks, nominal frame rate or duration differ. A timing-preserving conform is unavailable.".into());
    }
    let spans_match = |a: &Option<Vec<TrackSpan>>, b: &Option<Vec<TrackSpan>>, present: bool| {
        a.as_ref().zip(b.as_ref()).is_some_and(|(a, b)| {
            a.len() == b.len()
                && a.len() <= 32
                && present != a.is_empty()
                && a.iter().zip(b).all(|(a, b)| {
                    a.start.validated().is_ok()
                        && b.start.validated().is_ok()
                        && a.duration.validated().is_ok()
                        && b.duration.validated().is_ok()
                        && a.duration.num > 0
                        && b.duration.num > 0
                        && a.start.compare(b.start).is_eq()
                        && a.duration.compare(b.duration).is_eq()
                })
        })
    };
    if !spans_match(&a.video_spans, &b.video_spans, a.video)
        || !spans_match(&a.audio_spans, &b.audio_spans, a.audio)
    {
        return Err("Original and proxy need matching native track starts and durations. Update the media helper if track spans are unavailable.".into());
    }
    Ok(())
}

fn digest(stamp: &SourceStamp, cancel: &AtomicBool) -> Result<String, String> {
    cancelled(cancel)?;
    stamp.check()?;
    let hash = crate::agents::story_plan::source_file_fingerprint(&stamp.canonical, cancel)?;
    stamp.check()?;
    Ok(hash)
}

fn linked_pair<'a>(
    doc: &'a Document,
    proxy_id: &str,
) -> Result<(&'a ProjectItem, &'a ProjectItem), String> {
    let links = links(doc)?;
    let original_id = links
        .get(proxy_id)
        .ok_or("No original is linked for this proxy")?;
    let proxy = asset(doc, proxy_id).ok_or("Proxy asset is missing")?;
    let original = asset(doc, original_id).ok_or("Original asset is missing")?;
    if !compatible(proxy, original) || !flat_link(&links, proxy_id, original_id) {
        return Err("Proxy and original media bindings are incompatible".into());
    }
    Ok((proxy, original))
}

/// Evidence for exactly one operator-confirmed same-start pair. A native
/// probe cannot establish editorial correspondence between distinct files.
pub struct VerifiedProxy {
    proxy_id: String,
    receipt: Receipt,
    proxy: SourceStamp,
    original: SourceStamp,
}

/// Call only after the operator confirms that source time zero in these two
/// files refers to the same moment. This may read large files on a worker.
pub fn verify_proxy_alignment(
    doc: &Document,
    proxy_id: &str,
    cancel: &AtomicBool,
) -> Result<VerifiedProxy, String> {
    let (proxy_item, original_item) = linked_pair(doc, proxy_id)?;
    let proxy = SourceStamp::read(proxy_item)?;
    let original = SourceStamp::read(original_item)?;
    matched_probe(
        proxy_item,
        original_item,
        &probe(&proxy, cancel)?,
        &probe(&original, cancel)?,
    )?;
    let receipt = Receipt {
        original_id: original_item.id.clone(),
        proxy_sha256: digest(&proxy, cancel)?,
        original_sha256: digest(&original, cancel)?,
    };
    proxy.check()?;
    original.check()?;
    Ok(VerifiedProxy {
        proxy_id: proxy_id.into(),
        receipt,
        proxy,
        original,
    })
}

/// Record verification through the usual Studio transaction. Refuse a late
/// receipt if the link or either bound file changed during verification.
pub fn store_proxy_verification(
    doc: &mut Document,
    verified: &VerifiedProxy,
) -> Result<(), String> {
    let (proxy, original) = linked_pair(doc, &verified.proxy_id)?;
    if original.id != verified.receipt.original_id
        || proxy.path.as_deref().map(Path::new) != Some(verified.proxy.bound.as_path())
        || original.path.as_deref().map(Path::new) != Some(verified.original.bound.as_path())
    {
        return Err("Proxy binding changed while verification was running".into());
    }
    verified.proxy.check()?;
    verified.original.check()?;
    let mut entries = receipts(doc)?;
    entries.insert(verified.proxy_id.clone(), verified.receipt.clone());
    write_receipts(doc, entries)
}

pub struct FinalOutput {
    document: Document,
    substitutions: BTreeMap<String, String>,
    sources: Vec<SourceStamp>,
}

impl FinalOutput {
    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn substitutions(&self) -> &BTreeMap<String, String> {
        &self.substitutions
    }

    /// Use before rendering and before publication to reject source changes
    /// after the byte verification performed by prepare_final_output.
    pub fn revalidate_sources(&self) -> Result<(), String> {
        self.sources.iter().try_for_each(SourceStamp::check)
    }
}

fn needed_compositions(doc: &Document, root: &str) -> Result<BTreeSet<String>, String> {
    let mut seen = BTreeSet::new();
    let mut queue = vec![root.to_owned()];
    while let Some(id) = queue.pop() {
        if seen.contains(&id) {
            continue;
        }
        let comp = doc
            .compositions
            .iter()
            .find(|comp| comp.id == id)
            .ok_or("Final output composition is missing")?;
        seen.insert(id);
        for source in comp.layers.iter().filter_map(|layer| layer.source.as_ref()) {
            if doc
                .compositions
                .iter()
                .any(|candidate| candidate.id == *source)
            {
                queue.push(source.clone());
            }
        }
    }
    Ok(seen)
}

/// Resolve only used, explicitly linked proxies in a disposable render copy.
/// This never changes the edit, captions or media files. Footage with no
/// recorded proxy link is not attested to be camera-original by this gate.
pub fn prepare_final_output(
    doc: &Document,
    composition_id: &str,
    cancel: &AtomicBool,
) -> Result<FinalOutput, String> {
    doc.validate().map_err(|e| e.to_string())?;
    cancelled(cancel)?;
    let scoped = needed_compositions(doc, composition_id)?;
    let links = links(doc)?;
    let receipts = receipts(doc)?;
    let mut substitutions = BTreeMap::new();
    let mut original_durations = BTreeMap::new();
    let mut sources = Vec::new();
    for comp in doc.compositions.iter().filter(|c| scoped.contains(&c.id)) {
        for id in comp.layers.iter().filter_map(|l| l.source.as_ref()) {
            if !links.contains_key(id) || substitutions.contains_key(id) {
                continue;
            }
            let (proxy_item, original_item) = linked_pair(doc, id)?;
            let receipt = receipts
                .get(id)
                .filter(|r| r.original_id == original_item.id)
                .ok_or_else(|| {
                    format!("Verify the linked original for proxy {id} before final output")
                })?;
            let proxy = SourceStamp::read(proxy_item)?;
            let original = SourceStamp::read(original_item)?;
            if digest(&proxy, cancel)? != receipt.proxy_sha256
                || digest(&original, cancel)? != receipt.original_sha256
            {
                return Err(format!(
                    "Proxy or original bytes changed for {id}. Verify again before final output."
                ));
            }
            let original_probe = probe(&original, cancel)?;
            matched_probe(
                proxy_item,
                original_item,
                &probe(&proxy, cancel)?,
                &original_probe,
            )?;
            original_durations.insert(id.clone(), original_probe.duration);
            substitutions.insert(id.clone(), original_item.id.clone());
            sources.extend([proxy, original]);
        }
    }
    let mut document = doc.clone();
    document.active_composition = Some(composition_id.to_owned());
    for comp in document
        .compositions
        .iter_mut()
        .filter(|c| scoped.contains(&c.id))
    {
        for layer in &mut comp.layers {
            if let Some(proxy_id) = layer.source.as_ref() {
                if let Some(original) = substitutions.get(proxy_id) {
                    let end = layer.timing.as_ref().map_or(comp.duration, |timing| {
                        if timing.out_point.compare(comp.duration).is_lt() {
                            timing.out_point
                        } else {
                            comp.duration
                        }
                    });
                    if crate::evaluate::source_time(layer, end)
                        .map_err(|e| e.to_string())?
                        .seconds()
                        > original_durations[proxy_id] + 0.000_001
                    {
                        return Err(format!(
                            "Original for proxy {proxy_id} ends before the used source interval."
                        ));
                    }
                    layer.source = Some(original.clone());
                }
            }
        }
    }
    document.validate().map_err(|e| e.to_string())?;
    let output = FinalOutput {
        document,
        substitutions,
        sources,
    };
    output.revalidate_sources()?;
    cancelled(cancel)?;
    Ok(output)
}

/// Inspect the staged edit with the same native probe used for conform. A
/// successful encoder receipt alone cannot establish that speech survived.
pub fn verify_delivery_movie(
    path: &Path,
    frames: i64,
    fps: crate::document::Time,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let stamp = SourceStamp::read_path(path)?;
    let result = probe(&stamp, cancel)?;
    let rate = fps.seconds();
    let expected = frames as f64 / rate;
    let spans = result.video_spans.as_deref().unwrap_or_default();
    if !result.audio || !result.video || result.audio_spans.as_ref().is_none_or(Vec::is_empty) {
        return Err("Staged delivery is missing picture or its speech audio track.".into());
    }
    if !result
        .fps
        .is_some_and(|actual| (actual - rate).abs() <= 0.01)
        || spans.len() != 1
        || spans[0].start.seconds().abs() > 0.002
        || (spans[0].duration.seconds() - expected).abs() > (0.5 / rate).max(0.002)
    {
        return Err("Staged delivery frame rate, start or duration differs from the approved full timeline.".into());
    }
    Ok(())
}

/// Keep file identities for the linked sound and picture in a delivery review,
/// even when a source is authored directly or the artist chooses proxy review.
pub fn prepare_delivery_output(
    doc: &Document,
    composition_id: &str,
    conform_originals: bool,
    cancel: &AtomicBool,
) -> Result<FinalOutput, String> {
    if conform_originals {
        let scoped = needed_compositions(doc, composition_id)?;
        let declared = links(doc)?;
        let used_proxies: BTreeSet<_> = doc
            .compositions
            .iter()
            .filter(|comp| scoped.contains(&comp.id))
            .flat_map(|comp| {
                comp.layers
                    .iter()
                    .filter_map(|layer| layer.source.as_deref())
            })
            .filter(|id| declared.contains_key(*id))
            .collect();
        for id in used_proxies {
            cancelled(cancel)?;
            if let Some(status) = inspect_proxy(doc, id)? {
                if status.availability != OriginalAvailability::LocalFile {
                    let name = asset(doc, id).map_or(id, |item| item.name.as_str());
                    return Err(format!("The original for {name} is missing, unavailable, or incompatible. Relink and verify it for a master, or choose Proxy review."));
                }
            }
        }
    }
    let mut output = if conform_originals {
        prepare_final_output(doc, composition_id, cancel)?
    } else {
        doc.validate().map_err(|error| error.to_string())?;
        let mut document = doc.clone();
        document.active_composition = Some(composition_id.to_owned());
        FinalOutput {
            document,
            substitutions: BTreeMap::new(),
            sources: Vec::new(),
        }
    };
    let scoped = needed_compositions(&output.document, composition_id)?;
    let used: BTreeSet<_> = output
        .document
        .compositions
        .iter()
        .filter(|comp| scoped.contains(&comp.id))
        .flat_map(|comp| {
            comp.layers
                .iter()
                .filter_map(|layer| layer.source.as_deref())
        })
        .collect();
    for asset in output.document.assets.iter().filter(|asset| {
        used.contains(asset.id.as_str())
            && (matches!(asset.kind.as_str(), "audio" | "video")
                || matches!(asset.kind.as_str(), "image" | "vector") && asset.path.is_some())
    }) {
        cancelled(cancel)?;
        let stamp = SourceStamp::read(asset)
            .map_err(|error| format!("Check the linked media for {}: {error}", asset.name))?;
        if !output
            .sources
            .iter()
            .any(|source| source.bound == stamp.bound)
        {
            output.sources.push(stamp);
        }
    }
    output.revalidate_sources()?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn media(id: &str, kind: &str, duration: f64) -> ProjectItem {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": id, "type": kind, "duration": duration,
            "path": "qualified-later.mov", "size": [640, 360], "colorLinear": [1, 1, 1, 1]
        }))
        .unwrap()
    }

    #[test]
    fn declaration_is_explicit_and_reports_missing_original_without_fallback() {
        let mut project = crate::editor::blank();
        project.assets.extend([
            media("proxy", "video", 3.98),
            media("original", "video", 4.0),
            media("other-copy", "video", 4.0),
        ]);
        assert_eq!(inspect_proxy(&project, "proxy").unwrap(), None);
        set_proxy_original(&mut project, "proxy", "original").unwrap();
        assert_eq!(
            inspect_proxy(&project, "proxy")
                .unwrap()
                .unwrap()
                .availability,
            OriginalAvailability::UnavailablePath
        );
        project.assets.retain(|a| a.id != "original");
        assert_eq!(
            inspect_proxy(&project, "proxy").unwrap(),
            Some(ProxyStatus {
                original_id: "original".into(),
                availability: OriginalAvailability::MissingAsset,
            })
        );
        assert!(clear_proxy_original(&mut project, "proxy").unwrap());
        assert!(!project.extensions.contains_key(EXTENSION));
    }

    #[test]
    fn rejects_kind_and_duration_mismatches_and_chained_links() {
        let mut project = crate::editor::blank();
        project.assets.extend([
            media("proxy", "video", 4.0),
            media("original", "video", 4.0),
            media("third", "video", 4.0),
            media("wrong-duration", "video", 5.0),
            media("wrong-kind", "audio", 4.0),
        ]);
        assert!(set_proxy_original(&mut project, "proxy", "wrong-duration").is_err());
        assert!(set_proxy_original(&mut project, "proxy", "wrong-kind").is_err());
        set_proxy_original(&mut project, "proxy", "original").unwrap();
        assert!(set_proxy_original(&mut project, "original", "third").is_err());
        assert!(set_proxy_original(&mut project, "third", "proxy").is_err());
    }
    #[test]
    fn delivery_fails_closed_on_an_unverified_proxy() {
        let mut project = crate::editor::blank();
        project.assets.extend([
            media("proxy", "video", 4.0),
            media("original", "video", 4.0),
        ]);
        let base = project.composition().id.clone();
        set_proxy_original(&mut project, "proxy", "original").unwrap();
        crate::editor::feature(&mut project, "project-items.v1");
        crate::editor::feature(&mut project, "media-sources.v1");
        let (_, command) = crate::editor::instance(&project, "proxy").unwrap();
        let crate::session::Command::ReplaceDocument { document } = command else {
            panic!("expected media instance");
        };
        project = document;
        let result = prepare_final_output(&project, &base, &AtomicBool::new(false));
        assert!(result.err().unwrap().contains("Verify the linked original"));
        assert!(project
            .composition()
            .layers
            .iter()
            .any(|layer| layer.source.as_deref() == Some("proxy")));
    }

    #[test]
    fn native_probe_mismatch_rejects_conform() {
        let proxy = media("proxy", "video", 4.0);
        let original = media("original", "video", 4.0);
        let span = TrackSpan {
            start: crate::document::Time::new(0, 1).unwrap(),
            duration: crate::document::Time::new(4, 1).unwrap(),
        };
        let p = Probe {
            duration: 4.0,
            audio: true,
            video: true,
            fps: Some(24.0),
            video_spans: Some(vec![span.clone()]),
            audio_spans: Some(vec![span]),
        };
        assert!(matched_probe(&proxy, &original, &p, &p).is_ok());
        let mut changed = p.clone();
        changed.fps = Some(30.);
        assert!(matched_probe(&proxy, &original, &p, &changed).is_err());
        let mut changed = p.clone();
        changed.audio_spans.as_mut().unwrap()[0].start = crate::document::Time::new(1, 24).unwrap();
        assert!(matched_probe(&proxy, &original, &p, &changed).is_err());
        let mut missing = p.clone();
        missing.video_spans = None;
        assert!(matched_probe(&proxy, &original, &p, &missing).is_err());
    }
}
