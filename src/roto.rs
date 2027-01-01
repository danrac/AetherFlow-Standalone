//! Source-locked, durable Roto Brush authoring and immutable matte assets.
use crate::{
    document::{Document, LayerTiming, Time},
    error, media, Result,
};
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, OnceLock,
    },
};
pub const EXT: &str = "org.aetherflow.roto-brush";
pub const MAX_SPAN: i64 = 48;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    pub id: String,
    pub frame: i64,
    pub mode: String,
    pub radius: f64,
    pub points: Vec<[f64; 2]>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub frame: i64,
    pub identity: media::FrameIdentity,
    pub alpha: String,
    pub segmentation: String,
    pub alpha_hash: String,
    pub segmentation_hash: String,
    pub size: [u32; 2],
    pub revision: u64,
    pub frozen: bool,
    #[serde(default)]
    pub absent: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finish {
    pub shift: i32,
    pub feather: u32,
    pub gamma: f64,
    pub contrast: f64,
    pub invert: bool,
    pub amount: f64,
}
impl Default for Finish {
    fn default() -> Self {
        Self {
            shift: 0,
            feather: 0,
            gamma: 1.,
            contrast: 1.,
            invert: false,
            amount: 1.,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Backend {
    pub source_commit: String,
    pub config: String,
    pub checkpoint_sha256: String,
    pub preprocessing: String,
    pub matting: String,
    pub maximum_refinement_dimension: u32,
}
impl Default for Backend {
    fn default() -> Self {
        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("../native/roto/model-manifest.json"))
                .expect("built-in model manifest");
        Self {
            source_commit: manifest["source_commit"].as_str().unwrap().into(),
            config: manifest["config"].as_str().unwrap().into(),
            checkpoint_sha256: manifest["sha256"].as_str().unwrap().into(),
            preprocessing: "oriented-srgb-v1/jpeg100-model/png-refine/prompt32-v1".into(),
            matting: "pymatting-1.1.13/cf-f64-band-v1".into(),
            maximum_refinement_dimension: 512,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Object {
    pub version: u32,
    pub id: String,
    pub name: String,
    pub composition: String,
    pub layer: String,
    pub source: String,
    pub fingerprint: String,
    pub timing: Option<LayerTiming>,
    pub fps: Time,
    pub source_size: [u32; 2],
    pub revision: u64,
    pub model: String,
    #[serde(default)]
    pub backend: Backend,
    pub enabled: bool,
    pub first: i64,
    pub last: i64,
    pub seed: i64,
    pub band: f64,
    pub strokes: Vec<Stroke>,
    pub frames: Vec<Frame>,
    pub finish: Finish,
}
fn fail(s: impl std::fmt::Display) -> crate::Error {
    error("ROTO_ERROR", "Roto Brush", &s.to_string())
}
pub fn read(doc: &Document) -> Vec<Object> {
    doc.extensions
        .get(EXT)
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}
pub fn effect_mode(doc: &Document) -> bool {
    doc.required_features.iter().any(|f| f == "roto-effect.v1")
}
/// Upgrade source-stage Roto projects once; subsequent effect deletion stays a deletion.
pub fn migrate_effects(doc: &mut Document) {
    if effect_mode(doc) || read(doc).is_empty() {
        return;
    }
    for o in read(doc) {
        if let Some(l) = doc
            .compositions
            .iter_mut()
            .find(|c| c.id == o.composition)
            .and_then(|c| c.layers.iter_mut().find(|l| l.id == o.layer))
        {
            let mut e = crate::effects::default_effect("roto_brush");
            e.enabled = o.enabled;
            l.effects.insert(0, e);
        }
    }
    for f in ["roto-effect.v1", "color-effects.v1", "image-effects.v1"] {
        crate::editor::feature(doc, f);
    }
}
pub fn attached(doc: &Document, layer: &crate::document::Layer) -> bool {
    if effect_mode(doc) {
        layer
            .effects
            .iter()
            .any(|e| e.kind == "roto_brush" && e.enabled)
    } else {
        read(doc).iter().any(|o| o.layer == layer.id && o.enabled)
    }
}
pub fn store(doc: &mut Document, objects: &[Object]) -> Result<()> {
    doc.extensions
        .insert(EXT.into(), serde_json::to_value(objects).map_err(fail)?);
    crate::editor::feature(doc, "roto-brush.v1");
    migrate_effects(doc);
    validate(doc)
}
/// A subject is authored by the layer's Roto effect, not by its source
/// footage. Detach only this layer's subject, leaving asset records and files
/// intact for Undo and for any other references. Never touch legacy
/// source-stage subjects until their effect migration has run.
pub fn detach_layer_subjects(doc: &mut Document, composition: &str, layer: &str) -> Result<()> {
    if !effect_mode(doc) {
        return Ok(());
    }
    let Some(value) = doc.extensions.get_mut(EXT) else {
        return Ok(());
    };
    let mut objects: Vec<Object> = serde_json::from_value(value.clone()).map_err(fail)?;
    let old_len = objects.len();
    objects.retain(|object| object.composition != composition || object.layer != layer);
    if objects.len() != old_len {
        *value = serde_json::to_value(&objects).map_err(fail)?;
    }
    Ok(())
}

pub fn validate(doc: &Document) -> Result<()> {
    let Some(v) = doc.extensions.get(EXT) else {
        return Ok(());
    };
    let objects: Vec<Object> = serde_json::from_value(v.clone()).map_err(fail)?;
    if !doc.required_features.iter().any(|f| f == "roto-brush.v1") || objects.len() > 16 {
        return Err(fail("Invalid roto feature/count"));
    }
    let mut ids = std::collections::BTreeSet::new();
    for o in &objects {
        if (effect_mode(doc) || o.enabled)
            && doc
                .compositions
                .iter()
                .filter(|c| c.id == o.composition)
                .flat_map(|c| &c.layers)
                .any(|l| l.id == o.layer && l.scene_3d && attached(doc, l))
        {
            return Err(fail(
                "Disable Roto Brush before converting this layer to 3D",
            ));
        }
        o.fps.validated()?;
        if o.fps.num <= 0 {
            return Err(fail("Invalid roto frame rate"));
        }
        if o.version != 1
            || o.id.is_empty()
            || !ids.insert(&o.id)
            || o.first < 0
            || o.last < o.first
            || o.last - o.first >= MAX_SPAN
            || o.seed < o.first
            || o.seed > o.last
            || o.strokes.len() > 256
            || o.frames.len() > 96
            || o.source_size.contains(&0)
            || o.source_size.iter().any(|d| *d > 16384)
        {
            return Err(fail("Invalid roto object/span"));
        }
        if !(1. ..=32.).contains(&o.band)
            || !(0.1..=5.).contains(&o.finish.gamma)
            || !(0.1..=5.).contains(&o.finish.contrast)
            || !(0. ..=1.).contains(&o.finish.amount)
            || o.finish.shift.unsigned_abs() > 16
            || o.finish.feather > 16
        {
            return Err(fail("Invalid matte controls"));
        }
        for s in &o.strokes {
            if s.points.is_empty()
                || s.points.len() > 4096
                || !(0.5..=512.).contains(&s.radius)
                || ![
                    "foreground",
                    "background",
                    "unknown",
                    "known_foreground",
                    "known_background",
                ]
                .contains(&s.mode.as_str())
                || s.points
                    .iter()
                    .flatten()
                    .any(|p| !p.is_finite() || p.abs() > 32768.)
            {
                return Err(fail("Invalid roto stroke"));
            }
        }
        let mut frame_ids = std::collections::BTreeSet::new();
        for f in &o.frames {
            f.identity.requested.validated()?;
            f.identity.pts.validated()?;
            if !frame_ids.insert(f.frame)
                || f.identity.full_size != o.source_size
                || f.identity.pixel_aspect != 1.
                || f.identity.fingerprint != o.fingerprint
                || !f.alpha_hash.bytes().all(|b| b.is_ascii_hexdigit())
                || !f.segmentation_hash.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(fail("Invalid roto frame identity"));
            }
            if f.size.contains(&0)
                || f.size.iter().any(|v| *v > 512)
                || f.alpha_hash.len() != 16
                || f.segmentation_hash.len() != 16
            {
                return Err(fail("Invalid matte asset record"));
            }
        }
    }
    Ok(())
}
pub fn hash(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).map_err(fail)?;
    if f.metadata().map_err(fail)?.len() > 16 * 1024 * 1024 {
        return Err(fail("Matte asset too large"));
    }
    let mut h = 0xcbf29ce484222325u64;
    let mut b = [0u8; 8192];
    loop {
        let n = f.read(&mut b).map_err(fail)?;
        if n == 0 {
            break;
        }
        for v in &b[..n] {
            h ^= *v as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    Ok(format!("{h:016x}"))
}
#[derive(Clone)]
pub struct Matte {
    pub width: u32,
    pub height: u32,
    pub alpha: Vec<f32>,
}
impl Matte {
    /// Bilinear, edge-clamped coverage. Normalized source edges are zero and one.
    pub fn sample(&self, uv: [f64; 2]) -> f64 {
        let x = (uv[0] * self.width as f64 - 0.5).clamp(0., self.width as f64 - 1.);
        let y = (uv[1] * self.height as f64 - 0.5).clamp(0., self.height as f64 - 1.);
        let (x0, y0) = (x.floor() as u32, y.floor() as u32);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let at = |xx, yy| self.alpha[(yy * self.width + xx) as usize] as f64;
        let (fx, fy) = (x - x0 as f64, y - y0 as f64);
        (at(x0, y0) * (1. - fx) + at(x1, y0) * fx) * (1. - fy)
            + (at(x0, y1) * (1. - fx) + at(x1, y1) * fx) * fy
    }
}
type MatteCache = Vec<(String, Arc<Matte>)>;
static CACHE: OnceLock<Mutex<MatteCache>> = OnceLock::new();
static CPU_FINISH_REFERENCE_CALLS: AtomicU64 = AtomicU64::new(0);
/// Count explicit CPU matte finishing/reference calls for migration tests.
pub fn cpu_finish_reference_calls() -> u64 {
    CPU_FINISH_REFERENCE_CALLS.load(Ordering::Relaxed)
}
pub fn reset_cpu_finish_reference_calls() {
    CPU_FINISH_REFERENCE_CALLS.store(0, Ordering::Relaxed);
}
pub fn purge() {
    if let Some(c) = CACHE.get() {
        c.lock().unwrap().clear();
    }
}
fn asset(doc: &Document, id: &str) -> Result<std::path::PathBuf> {
    doc.assets
        .iter()
        .find(|a| a.id == id)
        .and_then(|a| a.path.as_ref())
        .map(Into::into)
        .ok_or_else(|| fail("Missing project-owned matte; restore or regenerate it"))
}
pub fn load(doc: &Document, frame: &Frame, finish: &Finish) -> Result<Arc<Matte>> {
    CPU_FINISH_REFERENCE_CALLS.fetch_add(1, Ordering::Relaxed);
    let path = asset(doc, &frame.alpha)?;
    let signature = hash(&path)?;
    if signature != frame.alpha_hash {
        return Err(fail("Corrupt matte asset; restore or regenerate it"));
    }
    let key = format!(
        "{}:{}:{}",
        path.display(),
        signature,
        serde_json::to_string(finish).map_err(fail)?
    );
    let cache = CACHE.get_or_init(|| Mutex::new(vec![]));
    if let Some((_, m)) = cache.lock().unwrap().iter().find(|(k, _)| k == &key) {
        return Ok(m.clone());
    }
    let image = image::open(path).map_err(fail)?.to_luma16();
    let (w, h) = image.dimensions();
    if [w, h] != frame.size {
        return Err(fail("Matte dimensions changed"));
    }
    let mut alpha: Vec<f32> = image.pixels().map(|p| p.0[0] as f32 / 65535.).collect();
    // Linear scalar coverage, image-pixel finishing on the stored refinement raster.
    if finish.shift != 0 {
        let r = finish.shift.unsigned_abs() as i32;
        // A separable square morphology is identical to the full square kernel.
        for axis in 0..2 {
            let original = alpha.clone();
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    let mut v = if finish.shift > 0 { 0f32 } else { 1f32 };
                    for d in -r..=r {
                        let (xx, yy) = if axis == 0 {
                            ((x + d).clamp(0, w as i32 - 1), y)
                        } else {
                            (x, (y + d).clamp(0, h as i32 - 1))
                        };
                        let q = original[(yy as u32 * w + xx as u32) as usize];
                        v = if finish.shift > 0 { v.max(q) } else { v.min(q) };
                    }
                    alpha[(y as u32 * w + x as u32) as usize] = v;
                }
            }
        }
    }
    if finish.feather > 0 {
        let r = finish.feather as i32;
        for axis in 0..2 {
            let original = alpha.clone();
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    let mut v = 0.;
                    for d in -r..=r {
                        let (xx, yy) = if axis == 0 {
                            ((x + d).clamp(0, w as i32 - 1), y)
                        } else {
                            (x, (y + d).clamp(0, h as i32 - 1))
                        };
                        v += original[(yy as u32 * w + xx as u32) as usize];
                    }
                    alpha[(y as u32 * w + x as u32) as usize] = v / (2 * r + 1) as f32;
                }
            }
        }
    }
    for v in &mut alpha {
        *v = (((*v as f64 - 0.5) * finish.contrast + 0.5)
            .clamp(0., 1.)
            .powf(1. / finish.gamma)) as f32;
        if finish.invert {
            *v = 1. - *v;
        }
        *v = 1. - finish.amount as f32 + *v * finish.amount as f32;
    }
    let m = Arc::new(Matte {
        width: w,
        height: h,
        alpha,
    });
    let mut c = cache.lock().unwrap();
    if c.len() >= 16 {
        c.remove(0);
    }
    c.push((key, m.clone()));
    Ok(m)
}
pub fn layer_matte(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    strict: bool,
) -> Result<Option<Arc<Matte>>> {
    let Some((frame, finish)) = layer_matte_frame(doc, layer, time, strict)? else {
        return Ok(None);
    };
    load(doc, &frame, &finish).map(Some)
}

/// Return the validated immutable frame record and finishing controls without
/// decoding or processing its pixels. GPU renderers use this to keep matte
/// finishing resident; explicit CPU reference callers can continue through
/// `layer_matte`.
pub fn layer_matte_frame(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    strict: bool,
) -> Result<Option<(Frame, Finish)>> {
    if !attached(doc, layer) {
        return Ok(None);
    }
    if effect_mode(doc)
        && layer
            .effects
            .iter()
            .find(|e| e.kind == "roto_brush")
            .is_some_and(|e| crate::effects::animated(e, time).amount <= 0.)
    {
        return Ok(None);
    }
    let Some(o) = read(doc)
        .into_iter()
        .find(|o| o.layer == layer.id && (effect_mode(doc) || o.enabled))
    else {
        if strict {
            return Err(fail(
                "Initialize and Freeze Roto Brush in the layer's Item Viewer before export",
            ));
        }
        return Ok(None);
    };
    if layer.source.as_deref() != Some(o.source.as_str()) || doc.composition().id != o.composition {
        return Err(fail(
            "Roto layer/source binding changed; create a new subject",
        ));
    }
    if layer.scene_3d {
        return Err(fail("Roto Brush currently requires a 2D footage layer"));
    }
    if layer.timing != o.timing || doc.composition().fps != o.fps {
        return Err(fail(
            "Roto source timing changed; restore timing or analyze a new span",
        ));
    }
    let frame_f = time.seconds() * o.fps.num as f64 / o.fps.den as f64;
    if (frame_f < o.first as f64 || frame_f > o.last as f64)
        && !o
            .frames
            .iter()
            .any(|f| f.frozen && (f.frame as f64 - frame_f).abs() < 1e-6)
    {
        return Ok(None);
    }
    if (frame_f - frame_f.round()).abs() > 1e-6 {
        return Err(fail(
            "Roto currently requires frame-aligned sampling; disable motion blur for this span",
        ));
    }
    let Some(source) = doc.assets.iter().find(|a| a.id == o.source) else {
        return Err(fail("Roto source missing"));
    };
    if media::fingerprint(source)? != o.fingerprint {
        return Err(fail("Roto source changed; regenerate the matte"));
    }
    let f = o.frames.iter().find(|f| f.frame == frame_f.round() as i64);
    if let Some(f) = f {
        if strict && !f.frozen {
            return Err(fail("Freeze the approved roto range before export"));
        }
        if f.identity.requested != crate::evaluate::source_time(layer, time)? {
            return Err(fail("Roto frame timing mismatch"));
        }
        return Ok(Some((f.clone(), o.finish)));
    }
    if strict {
        Err(fail("Roto range has missing/unapproved frames"))
    } else {
        Ok(None)
    }
}
pub fn preflight(doc: &Document, first: i64, last: i64) -> Result<()> {
    fn at(doc: &Document, t: Time, depth: usize) -> Result<()> {
        if depth > 16 {
            return Err(fail("Composition nesting limit"));
        }
        for l in &doc.composition().layers {
            if !crate::evaluate::layer_active(l, t) {
                continue;
            }
            let matte = layer_matte(doc, l, t, true)?;
            if matte.is_some() && crate::motion_blur::active(doc) {
                return Err(fail(
                    "Disable motion blur for frozen roto export; subframe matte synthesis is unsupported",
                ));
            }
            if let Some(c) = l
                .source
                .as_ref()
                .and_then(|id| doc.compositions.iter().find(|c| &c.id == id))
            {
                let mut child = doc.clone();
                child.active_composition = Some(c.id.clone());
                at(&child, crate::evaluate::source_time(l, t)?, depth + 1)?;
            }
        }
        Ok(())
    }
    for f in first..=last {
        at(doc, crate::evaluate::frame_time(doc.composition(), f)?, 0)?;
    }
    Ok(())
}
pub fn invalidate_forward(o: &mut Object, frame: i64) {
    let old = o.revision;
    o.revision = o.revision.wrapping_add(1);
    for f in &mut o.frames {
        if (f.frame < frame || f.frame > o.last) && f.revision == old {
            f.revision = o.revision;
        }
    }
}
pub fn new(doc: &Document, layer: &str, frame: i64) -> Result<Object> {
    if read(doc).iter().any(|o| o.layer == layer) {
        return Err(fail(
            "This layer already has a Roto Brush subject; use the subject selector",
        ));
    }
    let t = crate::tracking::new(doc, layer, frame, 0)?;
    Ok(Object {
        version: 1,
        id: format!(
            "roto-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(fail)?
                .as_nanos()
        ),
        name: "Subject 1".into(),
        composition: t.composition,
        layer: t.layer,
        source: t.source,
        fingerprint: t.source_fingerprint,
        timing: t.source_timing,
        fps: t.composition_fps,
        source_size: t.full_size,
        revision: 1,
        model: "sam2.1_hiera_small".into(),
        backend: Backend::default(),
        enabled: true,
        first: frame,
        last: (frame + 23).min(t.last),
        seed: frame,
        band: 6.,
        strokes: vec![],
        frames: vec![],
        finish: Default::default(),
    })
}
pub fn freeze(doc: &Document, o: &mut Object) -> Result<()> {
    for frame in o.first..=o.last {
        let f = o
            .frames
            .iter()
            .find(|f| f.frame == frame && (f.frozen || f.revision == o.revision))
            .ok_or_else(|| fail("Freeze requires complete, current refined coverage"))?;
        load(doc, f, &o.finish)?;
        if hash(&asset(doc, &f.segmentation)?)? != f.segmentation_hash {
            return Err(fail("Segmentation asset is missing/corrupt"));
        }
    }
    for f in &mut o.frames {
        if f.frame >= o.first && f.frame <= o.last {
            f.frozen = true;
        }
    }
    Ok(())
}
