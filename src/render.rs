use crate::{
    document::{Document, Time},
    error, evaluate, Result,
};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    io::Read,
    sync::atomic::{AtomicU64, Ordering},
};

#[cfg(test)]
thread_local! {
    static FORCE_NESTED_GRAPH_WAVE_FRAME_FOR_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn set_nested_graph_wave_frame_for_test(force_frame: bool) -> bool {
    FORCE_NESTED_GRAPH_WAVE_FRAME_FOR_TEST.with(|setting| setting.replace(force_frame))
}

fn nested_graph_wave_sink_enabled() -> bool {
    #[cfg(test)]
    {
        !FORCE_NESTED_GRAPH_WAVE_FRAME_FOR_TEST.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        true
    }
}

static CPU_REFERENCE_RENDER_CALLS: AtomicU64 = AtomicU64::new(0);
static CPU_PRECISION_IMAGE_CALLS: AtomicU64 = AtomicU64::new(0);
static CPU_RGBA8_PACK_CALLS: AtomicU64 = AtomicU64::new(0);
static CPU_IMAGE_EXPORT_CALLS: AtomicU64 = AtomicU64::new(0);
const GPU_VECTOR_FRAME_CACHE_LIMIT: u64 = 256 * 1024 * 1024;
type GpuVectorFrameCacheEntry = (String, std::sync::Arc<crate::gpu_frame::GpuFrame>, u64);
type GpuVectorFrameCache = std::sync::Mutex<Vec<GpuVectorFrameCacheEntry>>;
static GPU_VECTOR_FRAME_CACHE: std::sync::OnceLock<GpuVectorFrameCache> =
    std::sync::OnceLock::new();
static GPU_VECTOR_FRAME_CACHE_GENERATION: AtomicU64 = AtomicU64::new(0);
static GPU_VECTOR_FRAME_CACHE_AGE: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
thread_local! {
    static AFFINE_BLEND_ROUTE_LAYERS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
mod explicit_stroke_effect_regression_tests {
    use super::*;

    struct TestPlugins {
        root: std::path::PathBuf,
        _runtime_guard: std::sync::MutexGuard<'static, ()>,
    }

    impl Drop for TestPlugins {
        fn drop(&mut self) {
            let empty = self.root.join("empty");
            let _ = crate::plugin_api::configure_external_effects(
                empty,
                std::collections::BTreeSet::new(),
            );
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn enable_test_effects() -> TestPlugins {
        let runtime_guard = crate::plugin_api::external_runtime_test_guard();
        let root = std::env::temp_dir().join(format!(
            "afs-explicit-stroke-effects-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let packages = root.join("packages");
        let empty = root.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        let source_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
        for name in ["invert", "exposure", "grayscale"] {
            let source = source_root.join(format!("external-{name}"));
            let package = packages.join(format!("external-{name}"));
            std::fs::create_dir_all(&package).unwrap();
            for file in [
                crate::plugin_api::MANIFEST_FILE,
                match name {
                    "invert" => "external_invert.wgsl",
                    "exposure" => "external_exposure.wgsl",
                    _ => "external_grayscale.wgsl",
                },
            ] {
                std::fs::copy(source.join(file), package.join(file)).unwrap();
            }
        }
        crate::plugin_api::configure_external_effects(
            &packages,
            std::collections::BTreeSet::from([
                "studio.aetherflow.invert".to_owned(),
                "studio.aetherflow.exposure".to_owned(),
                "studio.aetherflow.grayscale".to_owned(),
            ]),
        )
        .unwrap();
        TestPlugins {
            root,
            _runtime_guard: runtime_guard,
        }
    }

    fn fixture(bpc: u32, with_effects: bool) -> Document {
        let mut doc = crate::editor::blank();
        doc.composition_mut().width = 40;
        doc.composition_mut().height = 36;
        crate::precision::set(&mut doc, bpc).unwrap();
        let layer_id = doc.composition().layers[0].id.clone();
        doc.assets.push(crate::document::ProjectItem {
            path_geometry: Some(crate::document::PathGeometryV1 {
                version: 1,
                geometry_modifiers: vec![],
                closed: true,
                points: vec![
                    [8.0, 8.0],
                    [8.0, 8.0],
                    [8.0, 8.0],
                    [24.0, 8.0],
                    [24.0, 8.0],
                    [24.0, 8.0],
                    [24.0, 24.0],
                    [24.0, 24.0],
                    [24.0, 24.0],
                    [8.0, 24.0],
                    [8.0, 24.0],
                    [8.0, 24.0],
                ],
            }),
            primitive: None,
            shape: None,
            path: None,
            duration: None,
            id: "effect-path".into(),
            name: "Effect path".into(),
            kind: "solid".into(),
            size: [32.0, 32.0],
            color_linear: [0.12, 0.36, 0.78, 1.0],
        });
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        layer.source = Some("effect-path".into());
        layer.position = [2.0, 2.0];
        let mut style = crate::document::PathStyleV1::new_path_default(true);
        style.fill_enabled = true;
        style.stroke.enabled = true;
        style.stroke.width = 8.0;
        style.stroke.color_linear = Some([0.82, 0.17, 0.43, 1.0]);
        layer.path_style = Some(style);
        if with_effects {
            let mut invert = crate::effects::default_effect("invert");
            invert.amount = 0.5;
            invert.animation.insert(
                "amount".into(),
                crate::document::Track {
                    property: "amount".into(),
                    interpolation: "linear".into(),
                    keys: vec![
                        crate::document::Key {
                            time: Time::new(0, 1).unwrap(),
                            value: serde_json::json!(0.2),
                            tangents: None,
                        },
                        crate::document::Key {
                            time: Time::new(1, 1).unwrap(),
                            value: serde_json::json!(0.8),
                            tangents: None,
                        },
                    ],
                },
            );
            let mut exposure = crate::effects::default_effect("exposure");
            exposure.amount = 0.35;
            let mut grayscale = crate::effects::default_effect("grayscale");
            grayscale.amount = 0.65;
            layer.effects = vec![invert, exposure, grayscale];
        }
        crate::editor::feature(&mut doc, "project-items.v1");
        crate::editor::feature(&mut doc, "media-sources.v1");
        crate::editor::feature(&mut doc, "path-strokes.v1");
        crate::editor::feature(&mut doc, "color-effects.v1");
        crate::editor::feature(&mut doc, "image-effects.v1");
        doc.validate().unwrap();
        doc
    }

    fn scalar_effect(mut rgb: [f32; 3], invert_amount: f32, hdr: bool) -> [f32; 3] {
        for value in &mut rgb {
            *value = *value * (1.0 - invert_amount) + (1.0 - *value) * invert_amount;
        }
        let exposure = 2.0_f32.powf(0.35);
        for value in &mut rgb {
            *value *= exposure;
            if !hdr {
                *value = value.clamp(0.0, 1.0);
            }
        }
        let luminance = rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722;
        for value in &mut rgb {
            *value = *value * (1.0 - 0.65) + luminance * 0.65;
        }
        rgb
    }

    #[test]
    fn disabled_roto_effect_advances_matte_effect_iteration() {
        let mut doc = fixture(8, false);
        crate::editor::feature(&mut doc, "roto-effect.v1");
        let mut roto = crate::effects::default_effect("roto_brush");
        roto.enabled = false;
        doc.composition_mut().layers[0].effects = vec![roto];
        doc.validate().unwrap();

        let layer = &doc.composition().layers[0];
        let cancellation_checks = std::sync::atomic::AtomicUsize::new(0);
        let time = Time::new(0, 1).unwrap();
        let image = matte_layer_cancelable(&doc, layer, time, 0, 0, true, &|| {
            cancellation_checks.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 128
        })
        .expect("disabled Roto should be skipped and matte rendering should complete");

        let mut no_effect_doc = doc.clone();
        no_effect_doc.composition_mut().layers[0].effects.clear();
        let no_effect_layer = &no_effect_doc.composition().layers[0];
        let expected =
            matte_layer_cancelable(&no_effect_doc, no_effect_layer, time, 0, 0, true, &|| false)
                .expect("the no-effect reference fixture should render");

        assert_eq!((image.width, image.height), (40, 36));
        assert_eq!(
            (image.width, image.height),
            (expected.width, expected.height)
        );
        assert_eq!(image.time, expected.time);
        assert_eq!(image.role, expected.role);
        assert_eq!(
            image.pixels, expected.pixels,
            "disabled Roto must be a pixel no-op"
        );
        assert!(cancellation_checks.load(std::sync::atomic::Ordering::Relaxed) < 128);
    }

    #[test]
    #[ignore = "requires native Metal GPU; invoked by GPU validation"]
    fn gpu_explicit_stroke_effects_apply_once_after_fill_stroke_composition() {
        let _plugins = enable_test_effects();
        for bpc in [8, 16, 32] {
            let raw_doc = fixture(bpc, false);
            let raw_layer = &raw_doc.composition().layers[0];
            let raw = gpu_layer_frame(&raw_doc, raw_layer, Time::new(0, 1).unwrap(), &|| false)
                .unwrap()
                .unwrap()
                .readback_image()
                .unwrap();

            let effected = fixture(bpc, true);
            let layer = &effected.composition().layers[0];
            let hdr = crate::precision::hdr(&effected);
            let tolerance = match bpc {
                8 => 3.0 / 255.0,
                16 => 3.0 / 65535.0,
                _ => 5.0e-5,
            };
            for (time, invert_amount) in [
                (Time::new(0, 1).unwrap(), 0.2),
                (Time::new(1, 1).unwrap(), 0.8),
            ] {
                let actual = gpu_layer_frame(&effected, layer, time, &|| false)
                    .unwrap()
                    .unwrap()
                    .readback_image()
                    .unwrap();
                for (index, (raw_pixel, actual_pixel)) in
                    raw.pixels.iter().zip(&actual.pixels).enumerate()
                {
                    let alpha = raw_pixel[3];
                    assert!(
                        (actual_pixel[3] - alpha).abs() <= tolerance,
                        "bpc {bpc} time {} pixel {index} alpha {} != raw {alpha}",
                        time.seconds(),
                        actual_pixel[3]
                    );
                    if alpha <= 1.0e-6 {
                        continue;
                    }
                    let straight = [
                        raw_pixel[0] / alpha,
                        raw_pixel[1] / alpha,
                        raw_pixel[2] / alpha,
                    ];
                    let expected = scalar_effect(straight, invert_amount, hdr);
                    for channel in 0..3 {
                        let expected_premul = expected[channel] * alpha;
                        assert!(
                            (actual_pixel[channel] - expected_premul).abs() <= tolerance,
                            "bpc {bpc} time {} pixel {index} channel {channel}: actual {} != single-pass scalar {expected_premul} (raw {:?}, alpha {alpha})",
                            time.seconds(),
                            actual_pixel[channel],
                            raw_pixel
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
fn reset_affine_blend_route_layers() {
    AFFINE_BLEND_ROUTE_LAYERS.with(|layers| layers.borrow_mut().clear());
}

#[cfg(test)]
fn take_affine_blend_route_layers() -> Vec<String> {
    AFFINE_BLEND_ROUTE_LAYERS.with(|layers| std::mem::take(&mut *layers.borrow_mut()))
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize)]
pub struct GpuVectorFrameCacheStats {
    pub hits: u64,
    pub misses: u64,
}

thread_local! {
    static GPU_VECTOR_FRAME_CACHE_STATS: std::cell::Cell<GpuVectorFrameCacheStats> =
        const { std::cell::Cell::new(GpuVectorFrameCacheStats { hits: 0, misses: 0 }) };
}

pub fn reset_gpu_vector_frame_cache_stats() {
    GPU_VECTOR_FRAME_CACHE_STATS.with(|stats| stats.set(GpuVectorFrameCacheStats::default()));
}

pub fn gpu_vector_frame_cache_stats() -> GpuVectorFrameCacheStats {
    GPU_VECTOR_FRAME_CACHE_STATS.with(std::cell::Cell::get)
}

fn update_gpu_vector_frame_cache_stats(update: impl FnOnce(&mut GpuVectorFrameCacheStats)) {
    GPU_VECTOR_FRAME_CACHE_STATS.with(|stats| {
        let mut current = stats.get();
        update(&mut current);
        stats.set(current);
    });
}

/// Clear imported SVG/PDF/AI source frames and reject any in-flight publication.
/// Called with the other media caches during project teardown.
pub fn purge_gpu_vector_frame_cache() {
    crate::text_animation::purge();
    GPU_VECTOR_FRAME_CACHE_GENERATION.fetch_add(1, Ordering::SeqCst);
    if let Some(cache) = GPU_VECTOR_FRAME_CACHE.get() {
        if let Ok(mut cache) = cache.lock() {
            cache.clear();
        }
    }
    crate::gpu_mask_pages::purge_prepared_mask_geometry_cache();
    crate::gpu_mask_stack::purge_mask_coverage_cache();
}

/// Immutable sampling domain for a preview render. `authored` remains the
/// document coordinate system; `extent` is the actual resident pixel grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderTarget {
    pub authored: [u32; 2],
    pub extent: [u32; 2],
    pub divisor: u32,
}

impl RenderTarget {
    pub const PREVIEW_DIVISORS: [u32;3] = [1, 2, 4];

    pub fn for_composition(
        composition: &crate::document::Composition,
        divisor: u32,
    ) -> Result<Self> {
        if !Self::PREVIEW_DIVISORS.contains(&divisor) || composition.width == 0 || composition.height == 0 {
            return Err(error(
                "INVALID_VALUE",
                "render-target",
                "invalid preview target",
            ));
        }
        Ok(Self {
            authored: [composition.width, composition.height],
            extent: [
                composition.width.div_ceil(divisor),
                composition.height.div_ceil(divisor),
            ],
            divisor,
        })
    }

    pub fn full(composition: &crate::document::Composition) -> Self {
        Self {
            authored: [composition.width, composition.height],
            extent: [composition.width, composition.height],
            divisor: 1,
        }
    }

    pub fn authored_per_pixel(self) -> [f64; 2] {
        [
            self.authored[0] as f64 / self.extent[0] as f64,
            self.authored[1] as f64 / self.extent[1] as f64,
        ]
    }

    /// Isotropic authored-pixel control scale for scalar effects. The resample
    /// grid partitions the entire authored extent, including odd edge cells;
    /// use its geometric-mean pixel spacing rather than the nominal divisor.
    pub fn pixel_control_scale(self) -> f64 {
        let spacing = self.authored_per_pixel();
        1.0 / (spacing[0] * spacing[1]).sqrt()
    }

    /// Independent axis scales for authored pixel offsets and velocities.
    pub fn axis_pixel_control_scale(self) -> [f64; 2] {
        [
            f64::from(self.extent[0]) / f64::from(self.authored[0]),
            f64::from(self.extent[1]) / f64::from(self.authored[1]),
        ]
    }
}

fn scale_world_for_target(world: [f64; 6], target: RenderTarget) -> [f64; 6] {
    let scale = target.axis_pixel_control_scale();
    [
        world[0] * scale[0],
        world[1] * scale[1],
        world[2] * scale[0],
        world[3] * scale[1],
        world[4] * scale[0],
        world[5] * scale[1],
    ]
}

fn scale_inverse_for_target(inverse: [f64; 6], target: RenderTarget) -> [f64; 6] {
    let scale = target.authored_per_pixel();
    [
        inverse[0] * scale[0],
        inverse[1] * scale[0],
        inverse[2] * scale[1],
        inverse[3] * scale[1],
        inverse[4],
        inverse[5],
    ]
}

pub(crate) fn layer_requires_authored_extent(
    doc: &Document,
    layer: &crate::document::Layer,
) -> bool {
    crate::render_3d_image::for_layer(doc,&doc.composition().id,&layer.id).is_some() || layer.scene_3d
        || layer.source.as_deref().is_some_and(|source| {
            doc.assets
                .iter()
                .any(|asset| asset.id == source && asset.path_geometry.is_some())
        })
}

#[cfg(test)]
mod render_target_tests {
    use super::RenderTarget;
    use crate::editor;

    #[test]
    fn preview_target_keeps_authored_domain_and_uses_ceil_extent() {
        let mut doc = editor::blank();
        doc.composition_mut().width = 1921;
        doc.composition_mut().height = 1081;
        let original = doc.clone();
        for (divisor, extent) in [(1, [1921, 1081]), (2, [961, 541]), (4, [481, 271])] {
            let target = RenderTarget::for_composition(doc.composition(), divisor).unwrap();
            assert_eq!(target.authored, [1921, 1081]);
            assert_eq!(target.extent, extent);
            assert_eq!(target.divisor, divisor);
            let spacing = target.authored_per_pixel();
            assert!((spacing[0] * f64::from(extent[0]) - 1921.0).abs() < 1.0e-9);
            assert!((spacing[1] * f64::from(extent[1]) - 1081.0).abs() < 1.0e-9);
            assert!(
                (target.pixel_control_scale() - 1.0 / (spacing[0] * spacing[1]).sqrt()).abs()
                    < 1.0e-12
            );
            assert_eq!(doc, original);
        }
        assert_eq!(RenderTarget::full(doc.composition()).extent, [1921, 1081]);
        assert!(RenderTarget::for_composition(doc.composition(), 3).is_err());
    }
}

/// Process-local evidence for CPU pixel paths. Production-path tests can reset
/// this immediately before rendering and assert it remains zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuPixelPathCounters {
    pub reference_render_calls: u64,
    pub precision_image_calls: u64,
    pub rgba8_pack_calls: u64,
    pub image_export_calls: u64,
}

pub fn cpu_pixel_path_counters() -> CpuPixelPathCounters {
    CpuPixelPathCounters {
        reference_render_calls: CPU_REFERENCE_RENDER_CALLS.load(Ordering::Relaxed),
        precision_image_calls: CPU_PRECISION_IMAGE_CALLS.load(Ordering::Relaxed),
        rgba8_pack_calls: CPU_RGBA8_PACK_CALLS.load(Ordering::Relaxed),
        image_export_calls: CPU_IMAGE_EXPORT_CALLS.load(Ordering::Relaxed),
    }
}

pub fn reset_cpu_pixel_path_counters() {
    CPU_REFERENCE_RENDER_CALLS.store(0, Ordering::Relaxed);
    CPU_PRECISION_IMAGE_CALLS.store(0, Ordering::Relaxed);
    CPU_RGBA8_PACK_CALLS.store(0, Ordering::Relaxed);
    CPU_IMAGE_EXPORT_CALLS.store(0, Ordering::Relaxed);
}

fn read_bounded_outlined_svg(path: &std::path::Path, context: &str) -> Result<Vec<u8>> {
    const MAX_BYTES: u64 = 2 * 1024 * 1024;
    let mut file = std::fs::File::open(path)
        .map_err(|failure| error("MEDIA_ERROR", context, &failure.to_string()))?;
    let before = file
        .metadata()
        .map_err(|failure| error("MEDIA_ERROR", context, &failure.to_string()))?;
    if !before.is_file() || before.len() == 0 || before.len() > MAX_BYTES {
        return Err(error(
            "LIMIT_EXCEEDED",
            context,
            "outlined SVG source must be a file no larger than 2 MiB",
        ));
    }
    let mut bytes = Vec::with_capacity(before.len() as usize);
    file.by_ref()
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|failure| error("MEDIA_ERROR", context, &failure.to_string()))?;
    let after = file
        .metadata()
        .map_err(|failure| error("MEDIA_ERROR", context, &failure.to_string()))?;
    if bytes.is_empty()
        || bytes.len() as u64 > MAX_BYTES
        || bytes.len() as u64 != before.len()
        || before.len() != after.len()
        || before.modified().ok() != after.modified().ok()
    {
        return Err(error(
            "MEDIA_CHANGED",
            context,
            "outlined SVG source changed while it was being read",
        ));
    }
    Ok(bytes)
}

fn read_bounded_vector_svg(path: &std::path::Path, context: &str) -> Result<(Vec<u8>, String)> {
    crate::media::read_gpu_source_bytes_with_key(path, 16 * 1024 * 1024, context)
}

fn verify_vector_source_identity(
    path: &std::path::Path,
    captured_key: &str,
    context: &str,
) -> Result<()> {
    if crate::media::gpu_source_cache_key(path)? == captured_key {
        Ok(())
    } else {
        Err(error(
            "MEDIA_CHANGED_DURING_RENDER",
            context,
            "vector source was replaced while it was being rendered",
        ))
    }
}

struct GpuVectorFrameCacheKey<'a> {
    source_key: &'a str,
    profile: &'a str,
    depth: u8,
    hdr: bool,
}

fn render_cached_gpu_vector_frame(
    key: GpuVectorFrameCacheKey<'_>,
    time: Time,
    cancelled: &dyn Fn() -> bool,
    verify_identity: impl Fn() -> Result<()>,
    render: impl FnOnce() -> Result<(crate::gpu_frame::GpuFrame, String)>,
) -> Result<crate::gpu_frame::GpuFrame> {
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "render.vector-source",
            "vector source render was cancelled before cache lookup",
        ));
    }
    let context = crate::gpu_context::shared()
        .map_err(|failure| error("GPU_UNAVAILABLE", "render.vector-source", &failure))?;
    let device_identity = std::sync::Arc::as_ptr(&context) as usize;
    let cache_key = format!(
        "{}|{}|depth={}|hdr={}|device={device_identity:x}",
        key.profile, key.source_key, key.depth, key.hdr
    );
    let generation = GPU_VECTOR_FRAME_CACHE_GENERATION.load(Ordering::SeqCst);
    let cache = GPU_VECTOR_FRAME_CACHE.get_or_init(Default::default);
    let age = GPU_VECTOR_FRAME_CACHE_AGE.fetch_add(1, Ordering::Relaxed);
    if let Some(frame) = cache
        .lock()
        .map_err(|_| {
            error(
                "CACHE_ERROR",
                "render.vector-source",
                "frame cache poisoned",
            )
        })?
        .iter_mut()
        .find(|(key, _, _)| key == &cache_key)
        .map(|entry| {
            entry.2 = age;
            entry.1.clone()
        })
    {
        verify_identity()?;
        if generation != GPU_VECTOR_FRAME_CACHE_GENERATION.load(Ordering::SeqCst) {
            return Err(error(
                "CACHE_INVALIDATED_DURING_RENDER",
                "render.vector-source",
                "vector cache was purged during cache lookup",
            ));
        }
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "render.vector-source",
                "vector source render was cancelled before cache return",
            ));
        }
        update_gpu_vector_frame_cache_stats(|stats| {
            stats.hits = stats.hits.saturating_add(1);
        });
        return frame.with_time(time);
    }
    update_gpu_vector_frame_cache_stats(|stats| {
        stats.misses = stats.misses.saturating_add(1);
    });
    let (frame, rendered_source_key) = render()?;
    if rendered_source_key != key.source_key {
        return Err(error(
            "MEDIA_CHANGED_DURING_RENDER",
            "render.vector-source",
            "rendered bytes do not match the captured source identity",
        ));
    }
    verify_identity()?;
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "render.vector-source",
            "vector source render was cancelled before cache publication",
        ));
    }
    let bytes = u64::from(frame.width())
        .saturating_mul(u64::from(frame.height()))
        .saturating_mul(16);
    if bytes <= GPU_VECTOR_FRAME_CACHE_LIMIT
        && generation == GPU_VECTOR_FRAME_CACHE_GENERATION.load(Ordering::SeqCst)
    {
        let mut entries = cache.lock().map_err(|_| {
            error(
                "CACHE_ERROR",
                "render.vector-source",
                "frame cache poisoned",
            )
        })?;
        while entries
            .iter()
            .map(|(_, frame, _)| {
                u64::from(frame.width())
                    .saturating_mul(u64::from(frame.height()))
                    .saturating_mul(16)
            })
            .sum::<u64>()
            .saturating_add(bytes)
            > GPU_VECTOR_FRAME_CACHE_LIMIT
        {
            let Some(oldest) = entries
                .iter()
                .enumerate()
                .min_by_key(|(_, (_, _, age))| *age)
                .map(|(index, _)| index)
            else {
                break;
            };
            entries.remove(oldest);
        }
        entries.push((cache_key, std::sync::Arc::new(frame.clone()), age));
    }
    Ok(frame)
}

/// Render an imported SVG directly into a resident GPU frame while preserving
/// the identity of the bounded bytes that were parsed. This entry point is
/// shared by project-item preview callers that do not render a full Document.
pub fn render_vector_source_gpu_cancelable(
    path: &std::path::Path,
    time: Time,
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<(crate::gpu_frame::GpuFrame, String)> {
    if !path
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
    {
        return Err(error(
            "UNSUPPORTED_SOURCE",
            "render.vector-source",
            "the Item Viewer GPU vector route currently accepts SVG files",
        ));
    }
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "render.vector-source",
            "vector source render was cancelled before reading",
        ));
    }
    let (bytes, source_key) = read_bounded_vector_svg(path, "render.vector-source")?;
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "render.vector-source",
            "vector source render was cancelled after reading",
        ));
    }
    let frame = render_cached_gpu_vector_frame(
        GpuVectorFrameCacheKey {
            source_key: &source_key,
            profile: "svg-imported-vector-intrinsic-fit1920x1080-16m-v1",
            depth,
            hdr,
        },
        time,
        cancelled,
        || verify_vector_source_identity(path, &source_key, "render.vector-source"),
        || {
            Ok((
                crate::gpu_svg::render_vector_svg(&bytes, time, depth, hdr, cancelled)?,
                source_key.clone(),
            ))
        },
    )?;
    Ok((frame, source_key))
}

/// Render PDF/AI vector artwork through the same identity/profile-bound frame
/// cache used by imported SVG sources.
pub fn render_native_vector_source_gpu_cancelable(
    path: &std::path::Path,
    time: Time,
    depth: u8,
    hdr: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<(crate::gpu_frame::GpuFrame, String)> {
    if crate::media::gpu_native_artwork_kind(path)
        != Some(crate::media::GpuNativeArtworkKind::Vector)
    {
        return Err(error(
            "UNSUPPORTED_SOURCE",
            "render.native-vector-source",
            "the resident native vector route accepts PDF and AI assets",
        ));
    }
    let source_key = crate::media::gpu_source_cache_key(path)?;
    let frame = render_cached_gpu_vector_frame(
        GpuVectorFrameCacheKey {
            source_key: &source_key,
            profile: "pdf-ai-imported-vector-page-size-1m-v1",
            depth,
            hdr,
        },
        time,
        cancelled,
        || verify_vector_source_identity(path, &source_key, "render.native-vector-source"),
        || crate::media::render_gpu_native_artwork_with_key(path, time, depth, hdr, cancelled),
    )?;
    Ok((frame, source_key))
}

pub(crate) fn record_cpu_precision_image() {
    CPU_PRECISION_IMAGE_CALLS.fetch_add(1, Ordering::Relaxed);
}

pub(crate) fn record_cpu_image_export() {
    CPU_IMAGE_EXPORT_CALLS.fetch_add(1, Ordering::Relaxed);
}
#[derive(Debug, Default, Serialize, Clone, Copy, PartialEq, Eq)]
pub enum ImageRole {
    #[default]
    Color,
    Normal,
    Roughness,
    Metallic,
    Height,
    Occlusion,
}
impl ImageRole {
    pub fn is_color(&self) -> bool {
        *self == Self::Color
    }
}
#[derive(Debug, Serialize, Clone)]
pub struct Image {
    #[serde(skip_serializing_if = "ImageRole::is_color")]
    pub role: ImageRole,
    pub width: u32,
    pub height: u32,
    pub time: Time,
    pub pixels: Vec<[f32; 4]>,
}

/// A canonical layer contribution captured immediately before the composition
/// applies that layer's blend mode. The image already includes source sampling,
/// transforms, opacity, enabled effects, and its matte. It is full-canvas,
/// premultiplied linear color. It must never be run through those appearance
/// operations a second time.
///
/// The immutable document borrow prevents applying a contribution to another
/// snapshot that happens to reuse the same layer IDs and time.
#[derive(Debug, Clone)]
pub struct LayerContribution<'doc> {
    document: &'doc Document,
    pub(crate) composition_id: String,
    pub(crate) layer_id: String,
    pub(crate) time: Time,
    pub image: Image,
}

/// Render one non-3D layer's post-appearance, pre-blend contribution. Only the
/// active composition's node graph is bypassed; nested composition graphs and
/// canonical matte-source rendering remain enabled.
pub fn render_layer_contribution_cancelable<'doc>(
    doc: &'doc Document,
    composition_id: &str,
    layer_id: &str,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<LayerContribution<'doc>> {
    render_layer_contribution_at_depth_cancelable(doc, composition_id, layer_id, time, 0, cancelled)
}

pub(crate) fn render_layer_contribution_at_depth_cancelable<'doc>(
    doc: &'doc Document,
    composition_id: &str,
    layer_id: &str,
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<LayerContribution<'doc>> {
    crate::project_color::refuse_unqualified(doc,"render_layer_contribution_at_depth_cancelable")?;
    doc.validate()?;
    check_cancelled(cancelled)?;
    if depth >= 8 {
        return Err(error("LIMIT_EXCEEDED", "composition", "nesting limit"));
    }
    let composition = doc
        .compositions
        .iter()
        .find(|composition| composition.id == composition_id)
        .ok_or_else(|| error("MISSING_OBJECT", composition_id, "composition not found"))?;
    let layer = composition
        .layers
        .iter()
        .find(|layer| layer.id == layer_id)
        .ok_or_else(|| error("MISSING_OBJECT", layer_id, "layer not found"))?;
    if layer.scene_3d || layer.camera.is_some() || layer.light.is_some() {
        return Err(error(
            "UNSUPPORTED_LAYER_CONTRIBUTION",
            layer_id,
            "3D, camera, and light layers cannot be isolated from canonical scene evaluation",
        ));
    }
    if !layer.modifiers.is_empty() {
        return Err(error(
            "UNSUPPORTED_LAYER_CONTRIBUTION",
            layer_id,
            "modifier-expanded layers require per-instance contribution overrides",
        ));
    }
    let time = time.validated()?;
    if time.num < 0 || !time.compare(composition.duration).is_lt() {
        return Err(error(
            "TIME_OUT_OF_RANGE",
            "time",
            "composition range is [0,duration)",
        ));
    }
    if composition.motion_blur.enabled
        && composition
            .layers
            .iter()
            .any(|layer| layer.motion_blur && layer.visible)
    {
        return Err(error(
            "UNSUPPORTED_LAYER_CONTRIBUTION",
            layer_id,
            "active composition motion blur requires per-sample contribution overrides",
        ));
    }

    let mut isolated = doc.clone();
    isolated.active_composition = Some(composition_id.to_owned());
    if let Some(mut graph) = crate::node_graph::get(&isolated) {
        graph.enabled = false;
        crate::node_graph::store(&mut isolated, &graph);
    }
    let source = isolated
        .composition()
        .layers
        .iter()
        .find(|candidate| candidate.id == layer_id)
        .ok_or_else(|| error("MISSING_OBJECT", layer_id, "layer not found"))?;
    // force_visible is correct here: the composition compositor decides
    // whether to draw the layer, while matte consumers intentionally render
    // their matte source even when it is hidden in the layer stack.
    let image = matte_layer_cancelable(&isolated, source, time, depth, 0, true, cancelled)?;
    validate_contribution_image(
        &image,
        composition.width,
        composition.height,
        time,
        layer_id,
    )?;
    check_cancelled(cancelled)?;
    Ok(LayerContribution {
        document: doc,
        composition_id: composition_id.to_owned(),
        layer_id: layer_id.to_owned(),
        time,
        image,
    })
}

/// Recompose a contribution through the canonical active composition. The
/// active composition graph is bypassed for this call only; timeline order,
/// layer activity, blend modes, mattes, precision, and unrelated 3D groups
/// retain their normal renderer behavior.
pub fn composite_layer_contribution_cancelable(
    doc: &Document,
    time: Time,
    contribution: &LayerContribution<'_>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Image> {
    composite_layer_contributions_cancelable(doc, time, &[contribution], cancelled)
}

/// Recompose several top-level layer contributions in one canonical stack
/// traversal. Matte-source renders intentionally do not consult this map.
pub fn composite_layer_contributions_cancelable(
    doc: &Document,
    time: Time,
    contributions: &[&LayerContribution<'_>],
    cancelled: &dyn Fn() -> bool,
) -> Result<Image> {
    composite_layer_contributions_at_depth_cancelable(doc, time, contributions, 0, cancelled)
}

pub(crate) fn composite_layer_contributions_at_depth_cancelable(
    doc: &Document,
    time: Time,
    contributions: &[&LayerContribution<'_>],
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Image> {
    crate::project_color::refuse_unqualified(doc,"composite_layer_contributions_at_depth_cancelable")?;
    doc.validate()?;
    check_cancelled(cancelled)?;
    if depth >= 8 {
        return Err(error("LIMIT_EXCEEDED", "composition", "nesting limit"));
    }
    let time = time.validated()?;
    let mut overrides = BTreeMap::new();
    let mut target_composition: Option<&crate::document::Composition> = None;
    for contribution in contributions {
        if !std::ptr::eq(doc, contribution.document) {
            return Err(error(
                "STALE_LAYER_CONTRIBUTION",
                &contribution.layer_id,
                "contribution belongs to a different immutable document snapshot",
            ));
        }
        if time != contribution.time {
            return Err(error(
                "STALE_LAYER_CONTRIBUTION",
                &contribution.layer_id,
                "composition or render time does not match the layer contribution",
            ));
        }
        let composition = doc
            .compositions
            .iter()
            .find(|composition| composition.id == contribution.composition_id)
            .ok_or_else(|| {
                error(
                    "MISSING_OBJECT",
                    &contribution.composition_id,
                    "composition not found",
                )
            })?;
        if target_composition.is_some_and(|target| target.id != composition.id) {
            return Err(error(
                "INVALID_LAYER_CONTRIBUTION",
                &contribution.layer_id,
                "all overrides must belong to one composition",
            ));
        }
        target_composition = Some(composition);
        let layer = composition
            .layers
            .iter()
            .find(|layer| layer.id == contribution.layer_id)
            .ok_or_else(|| error("MISSING_OBJECT", &contribution.layer_id, "layer not found"))?;
        if layer.scene_3d || layer.camera.is_some() || layer.light.is_some() {
            return Err(error(
                "UNSUPPORTED_LAYER_CONTRIBUTION",
                &layer.id,
                "3D, camera, and light layers cannot be overridden independently",
            ));
        }
        if !layer.modifiers.is_empty() {
            return Err(error(
                "UNSUPPORTED_LAYER_CONTRIBUTION",
                &layer.id,
                "modifier-expanded layers require per-instance contribution overrides",
            ));
        }
        validate_contribution_image(
            &contribution.image,
            composition.width,
            composition.height,
            time,
            &layer.id,
        )?;
        if overrides
            .insert(contribution.layer_id.as_str(), *contribution)
            .is_some()
        {
            return Err(error(
                "INVALID_LAYER_CONTRIBUTION",
                &layer.id,
                "duplicate layer override",
            ));
        }
    }
    let composition = target_composition.ok_or_else(|| {
        error(
            "INVALID_LAYER_CONTRIBUTION",
            "composition",
            "at least one layer contribution is required",
        )
    })?;
    if composition.motion_blur.enabled
        && composition
            .layers
            .iter()
            .any(|layer| layer.motion_blur && layer.visible)
    {
        return Err(error(
            "UNSUPPORTED_LAYER_CONTRIBUTION",
            &composition.id,
            "active composition motion blur requires per-sample contribution overrides",
        ));
    }
    let mut canonical = doc.clone();
    canonical.active_composition = Some(composition.id.clone());
    if let Some(mut graph) = crate::node_graph::get(&canonical) {
        graph.enabled = false;
        crate::node_graph::store(&mut canonical, &graph);
    }
    if crate::modifiers::active(&canonical) {
        canonical = crate::modifiers::expand(&canonical, time)?;
    }
    let image = extended_composite_cancelable_with_override(
        &canonical,
        time,
        depth,
        cancelled,
        Some(&overrides),
    )?;
    let mut image = image;
    crate::precision::image(&canonical, &mut image);
    check_cancelled(cancelled)?;
    Ok(image)
}

fn validate_contribution_image(
    image: &Image,
    width: u32,
    height: u32,
    time: Time,
    layer_id: &str,
) -> Result<()> {
    let expected_len = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| error("LIMIT_EXCEEDED", layer_id, "canvas dimensions overflow"))?;
    if image.role != ImageRole::Color
        || image.width != width
        || image.height != height
        || image.time != time
        || image.pixels.len() != expected_len
        || image.pixels.iter().any(|pixel| {
            !pixel.iter().all(|value| value.is_finite()) || !(0.0..=1.0).contains(&pixel[3])
        })
    {
        return Err(error(
            "INVALID_LAYER_CONTRIBUTION",
            layer_id,
            "contribution must be full-canvas premultiplied linear color at the requested time with finite pixels and alpha in [0,1]",
        ));
    }
    Ok(())
}
/// CPU reference renderer. Production preview and export should use
/// [`at_time_gpu_cancelable`] so unsupported paths fail visibly.
pub fn at_frame(doc: &Document, frame: i64) -> Result<Image> {
    doc.validate()?;
    at_time(doc, evaluate::frame_time(doc.composition(), frame)?)
}
/// CPU reference renderer. Production preview and export should use
/// [`at_time_gpu_cancelable`] so unsupported paths fail visibly.
pub fn at_time(doc: &Document, time: Time) -> Result<Image> {
    doc.validate()?;
    at_time_inner(doc, time, 0)
}
/// Render a CPU frame while polling a caller-owned cancellation predicate at
/// composition, layer, and bounded raster-loop checkpoints.
pub fn at_time_cancelable(
    doc: &Document,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<Image> {
    doc.validate()?;
    at_time_inner_cancelable(doc, time, 0, cancelled)
}

// A render-scoped witness for the exact immutable Document already validated
// by the native GPU entry. This is not a cache or a revision guess. Internal
// clones/expanded/solo views are different addresses and must validate again.
// The borrow stays alive throughout this synchronous scope; no pointer is
// dereferenced, and RAII restores a nested caller even during unwinding.
thread_local! {
    static VALIDATED_MATERIAL_SOURCE: std::cell::Cell<Option<*const Document>> =
        const {std::cell::Cell::new(None)};
}
pub(crate) fn with_validated_material_source<T>(doc:&Document,work:impl FnOnce()->T)->T{
    struct Restore(Option<*const Document>);
    impl Drop for Restore{fn drop(&mut self){VALIDATED_MATERIAL_SOURCE.with(|s|s.set(self.0));}}
    let _restore=Restore(VALIDATED_MATERIAL_SOURCE.with(|s|s.replace(Some(doc as *const Document))));
    work()
}
pub(crate) fn material_source_validated_here(doc:&Document)->bool{
    VALIDATED_MATERIAL_SOURCE.with(|s|s.get()==Some(doc as *const Document))
}

/// Render a supported composition directly to a resident GPU frame.
///
/// This entry point is intentionally strict: unsupported layer families return
/// an error instead of silently crossing to the CPU pixel renderer. It is used
/// by Studio's ordinary preview path while source-family GPU stages are ported.
pub fn at_time_gpu_cancelable(
    doc: &Document,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    crate::missing_effects::require_available(doc)?;
    crate::gpu_scene::with_native_atlas_pressure_retry(doc,time,crate::gpu_scene::AtlasDemandRequest::Final,cancelled,||at_time_gpu_depth_cancelable(doc,time,0,cancelled))
}

/// Native Studio auxiliary view (Item, project thumbnail, shader sample or
/// workflow preview). Retain the original full authored pass, output extent,
/// material graph and exact pixels: only join the existing preview admission.
/// Actual Export/Final callers continue to use the unmodified entry point.
pub fn at_time_gpu_auxiliary_preview_cancelable(
    doc:&Document, time:Time, cancelled:&dyn Fn()->bool,
)->Result<crate::gpu_frame::GpuFrame>{
    crate::native_render_admission::with_auxiliary_preview(doc,cancelled,||at_time_gpu_cancelable(doc,time,cancelled))
}

/// Region Render is an editor-only native full-resolution Preview request.
/// It uses authored Preview passes (not the adaptive proxy) and retains
/// original camera/ray/texture coordinates. It never enters whole-frame
/// atmosphere/scene-stage/preview caches or any export path.
pub fn at_time_gpu_preview_region_cancelable(
    doc:&Document,time:Time,region:crate::region_render::RegionRect,cancelled:&dyn Fn()->bool
)->Result<crate::gpu_frame::GpuFrame>{
    doc.validate()?;
    crate::missing_effects::require_available(doc)?;
    // Same clean production scene as ordinary Preview, including the
    // original camera, complete geometry/lights/materials and ROI halo.
    // Guide overlays are separate editor-only compositing after native ROI.
    let production=crate::guide_layer::production(doc);let scene=production.as_ref().unwrap_or(doc);
    let frame=crate::gpu_scene::with_native_atlas_pressure_retry(scene,time,crate::gpu_scene::AtlasDemandRequest::PreviewRegion(region.pixels()),cancelled,||with_validated_material_source(scene,||crate::scene_render_settings::preview(||native_region_inner(scene,time,region,cancelled))))?;
    crate::guide_layer::overlay_region(doc,time,region,&frame,cancelled)
}
/// Final-setting native ROI oracle, separate from actual export/RAM.
pub fn at_time_gpu_region_cancelable(
    doc:&Document,time:Time,region:crate::region_render::RegionRect,cancelled:&dyn Fn()->bool
)->Result<crate::gpu_frame::GpuFrame>{
    doc.validate()?;
    crate::missing_effects::require_available(doc)?;
    let production=crate::guide_layer::production(doc);let doc=production.as_ref().unwrap_or(doc);
    crate::gpu_scene::with_native_atlas_pressure_retry(doc,time,crate::gpu_scene::AtlasDemandRequest::FinalRegion(region.pixels()),cancelled,||with_validated_material_source(doc,||native_region_inner(doc,time,region,cancelled)))
}
/// Stock native Levels is strictly pointwise: its shipped WGSL reads only the
/// addressed pixel, uses dimensions for bounds, and has no spatial source,
/// neighbor, global statistics or origin dependence. Require actual enabled
/// manifest + immutable shader snapshot, not merely the effect ID.
fn region_levels_adjustment_generation(doc:&Document,layer:&crate::document::Layer)->Option<u64>{
    if layer.kind!="adjustment"||layer.scene_3d||layer.blend!="normal"||layer.camera.is_some()||layer.light.is_some()
        ||layer.source.is_some()||layer.matte.is_some()||layer.shape.is_some()||layer.path_style.is_some()
        ||!layer.masks.is_empty()||layer.edge_feather!=0.||layer.material.is_some()||layer.extrusion.is_some()
        ||!layer.modifiers.is_empty()||!layer.animation_nodes.is_empty()||!layer.expressions.is_empty()
        ||crate::roto::attached(doc,layer){return None;}
    let mut active=layer.effects.iter().filter(|e|e.enabled).peekable();active.peek()?;
    if active.any(|e|e.kind!=crate::plugin_api::BUILTIN_LEVELS_ID||!e.animation.is_empty()||!e.expressions.is_empty()
        ||e.simulation_bake.is_some()||e.sprite_source.is_some()||e.emitter_source.is_some()||e.curve_emitter.is_some()
        ||e.particle_appearance.is_some()||e.particle_over_life.is_some()||!e.rain_inputs.is_empty()){return None;}
    let generation=crate::plugin_api::external_effect_generation()?;
    let (plugin,true)=crate::plugin_api::external_effect_plugin(crate::plugin_api::BUILTIN_LEVELS_ID)? else{return None;};
    let shader=crate::plugin_api::load_gpu_effect_shader(&plugin).ok()?;
    if !crate::gpu_frame_cse::is_exact_shipped_pure_compute(&plugin,&shader)
        ||crate::plugin_api::external_effect_generation()!=Some(generation){return None;}
    Some(generation)
}
// A standalone generated Density effect replaces its own source with
// transparent/in-scattered radiance. Its GPU stage never reads that source;
// only authored scene, time, precision and raster origin participate.
// Reject chains, masks, placement and non-full-frame layer transforms.
fn region_density_layer(doc:&Document,l:&crate::document::Layer)->bool{
    let c=doc.composition();
    let mut enabled=l.effects.iter().filter(|e|e.enabled);
    let Some(fx)=enabled.next()else{return false};
    l.kind=="solid"&&!l.scene_3d&&l.blend=="normal"&&l.camera.is_none()&&l.light.is_none()
        &&l.matte.is_none()&&l.shape.is_none()&&l.path_style.is_none()&&l.masks.is_empty()
        &&l.modifiers.is_empty()&&l.edge_feather==0.&&l.expressions.is_empty()&&l.animation_nodes.is_empty()
        &&l.tracks.is_empty()&&!crate::roto::attached(doc,l)
        &&l.size==[c.width as f64,c.height as f64]
        &&l.source.as_ref().is_none_or(|id|doc.assets.iter().any(|a|&a.id==id&&a.kind=="solid"&&a.path_geometry.is_none()))
        &&fx.kind==crate::volume::KIND&&enabled.next().is_none()
        &&crate::parenting::link(doc,&l.id).is_none_or(|p|p.parent.is_none()&&p.offset==crate::parenting::IDENTITY)
}
// Native sky is an independent source. For exact ROI retain its separately
// rendered authored full-domain gradient; never render a full 3D scene to crop.
fn region_gradient_layer(doc:&Document,l:&crate::document::Layer)->bool{
    if l.scene_3d||l.kind!="solid"||l.blend!="normal"||l.matte.is_some()||!l.masks.is_empty()
        ||!l.modifiers.is_empty()||l.shape.is_some()||l.edge_feather!=0.||crate::roto::attached(doc,l)
        ||l.source.as_ref().is_some_and(|id|!doc.assets.iter().any(|a|&a.id==id&&a.kind=="solid"&&a.path_geometry.is_none())){return false;}
    let mut active=l.effects.iter().filter(|e|e.enabled);
    active.next().is_some_and(|f|crate::effects::is_gradient(&f.kind))&&active.next().is_none()
}
fn native_region_inner(
    doc:&Document,time:Time,region:crate::region_render::RegionRect,cancelled:&dyn Fn()->bool
)->Result<crate::gpu_frame::GpuFrame>{
    use crate::region_render::{native_layer,tail_overlay,unsupported};
    check_cancelled(cancelled)?;
    let solo=evaluate::solo_render_scope(doc);let doc=solo.as_ref().unwrap_or(doc);
    let c=doc.composition();region.check(c.width,c.height)?;
    if crate::caustic_scope::effective(doc){return Err(unsupported("Water Caustics requires the complete native composition, Region not qualified"));}
    let time=time.validated()?;
    if time.num<0||!time.compare(c.duration).is_lt(){return Err(error("TIME_OUT_OF_RANGE","time","composition range is [0,duration)"));}
    if crate::project_color::active(doc){return Err(unsupported("This explicit project-color pipeline is not region-qualified"));}
    if crate::motion_blur::active(doc){return Err(unsupported("Region does not support motion blur"));}
    if crate::scene_render_settings::layout_requested(doc)||crate::scene_render_settings::wireframe_requested(doc)||viewport_projection(doc).is_some(){return Err(unsupported("Use the original Shaded composition camera for Region Render"));}
    if crate::scene_render_settings::effective_lens(doc,time)?.radius!=0.{return Err(unsupported("Region does not support depth of field"));}
    let passes=crate::scene_render_settings::effective(doc);
    if passes.wavefront_diffuse_gi||passes.wavefront_banded_residency{return Err(unsupported("Active wavefront/banded GI is not region-qualified; settings were not changed"));}
    if crate::node_graph::active(doc)||crate::render_3d_image::has_binding(doc){return Err(unsupported("Region does not support a full composition node/effect stage"));}
    if crate::modifiers::active(doc){
        let expanded=crate::modifiers::expand(doc,time)?;check_cancelled(cancelled)?;
        if crate::modifiers::active(&expanded){return Err(unsupported("Native modifier expansion did not resolve"));}
        return native_region_inner(&expanded,time,region,cancelled);
    }
    // Plan the same layer boundaries as the ordinary full native compositor:
    // cameras and global scene lights/nulls never split a group; every
    // ordinary layer does, even if inactive. Preflight *all* visible stages
    // before any GPU work, so unknown operators do not publish partial ROIs.
    enum Stage<'a>{Scene(Vec<&'a crate::document::Layer>),Overlay(&'a crate::document::Layer),LevelsAdjustment(&'a crate::document::Layer,u64),Density(&'a crate::document::Layer),Gradient(&'a crate::document::Layer)}
    let mut stages=Vec::new();
    let mut group=Vec::new();
    for id in &c.layer_order{
        let layer=c.layers.iter().find(|l|&l.id==id).ok_or_else(||unsupported("Invalid layer order"))?;
        if layer.camera.is_some()||layer.scene_3d&&(layer.light.is_some()||(layer.kind=="null"&&!crate::mograph3d::generator(layer))){continue;}
        let active=evaluate::layer_active(layer,time)||(crate::mograph3d::generator(layer)&&evaluate::layer_enabled(layer,time));
        if layer.scene_3d&&!active{continue;}
        if layer.scene_3d&&layer.blend=="normal"&&crate::gpu_scene::eligible_with_background(doc,&[layer]){
            if !native_layer(doc,layer){return Err(unsupported("Region requires native 3D geometry and material-local sources"));}
            group.push(layer);continue;
        }
        if !group.is_empty(){stages.push(Stage::Scene(std::mem::take(&mut group)));}
        if !active||layer.light.is_some()||layer.kind=="null"{continue;}
        // Match the canonical adjustment no-op: no enabled effects means
        // no pixel operation, but its layer still separates 3D groups.
        if layer.kind=="adjustment"{
            if layer.effects.iter().all(|e|!e.enabled){continue;}
            let generation=region_levels_adjustment_generation(doc,layer).ok_or_else(||unsupported(
                "Region supports only exact shipped native Levels on an unmasked ordinary adjustment; other active adjustment effects are not qualified"))?;
            stages.push(Stage::LevelsAdjustment(layer,generation));continue;
        }
        if region_density_layer(doc,layer){stages.push(Stage::Density(layer));continue;}
        if region_gradient_layer(doc,layer){stages.push(Stage::Gradient(layer));continue;}
        if !tail_overlay(doc,layer){return Err(unsupported("Region supports independent ordinary 2D image, text and flat solid stages, and exact unmasked native Levels adjustments only; nested, masks and nonnative 3D stages are not qualified"));}
        stages.push(Stage::Overlay(layer));
    }
    if !group.is_empty(){stages.push(Stage::Scene(group));}
    let scene_count=stages.iter().filter(|s|matches!(s,Stage::Scene(_))).count();
    if scene_count==0{return Err(unsupported("No eligible native 3D geometry in this frame"));}
    // Only the legacy screen-refraction branch samples previous composited
    // pixels. Native closed rays always retain full scene geometry, independently
    // of ROI. Worst-case screen displacement <= 8px, bilinear +1, denoise +4.
    // Conservatively charge 16px per scene boundary; walk backward and shrink
    // before each group so every contributing prior pixel is actually rendered.
    let reads_backdrop=doc.required_features.iter().any(|f|f=="screen-refraction.v1")&&passes.background_transmission;
    let grow:u32=if reads_backdrop{16}else{0};
    let requested=region.pixels();
    let work_for=|remaining:usize|region.grow(c.width,c.height,grow.saturating_mul(remaining as u32));
    if requested!=[0,0,c.width,c.height] && (0..scene_count).any(|n|work_for(n).pixels()==[0,0,c.width,c.height]){
        return Err(unsupported("Screen refraction and filter dependencies expand a native stage to the entire composition; no region published"));
    }
    let depth=crate::precision::depth(doc)as u8;let hdr=crate::precision::hdr(doc);
    // Retain the ordinary full-domain transparent backdrop binding. For
    // screen refraction only, populate its exact required previous ROI using
    // a native copy at its original origin (no full raster shading).
    let transparent=crate::gpu_compositor::GpuCanvas::new(c.width,c.height,time,depth,hdr)?.finish()?;
    let mut remaining=scene_count;
    let mut current=work_for(remaining);
    let [w,h]=current.extent();
    let mut canvas=crate::gpu_compositor::GpuCanvas::new(w,h,time,depth,hdr)?;
    let mut contributed=false;
    for stage in stages{
        check_cancelled(cancelled)?;
        match stage{
            Stage::Scene(layers)=>{
                remaining-=1;
                let next=work_for(remaining);
                let previous=canvas.finish()?;
                let background=if reads_backdrop&&contributed{
                    crate::region_render::sparse_background(&transparent,&previous,current,cancelled)?
                }else{transparent.clone()};
                let frame=crate::scene3d::render_region_gpu_frame(doc,&layers,time,&background,next,cancelled)?;
                let previous=if current==next{previous}else{
                    crate::region_render::subregion(&previous,current,next,cancelled)?
                };
                canvas=crate::gpu_compositor::GpuCanvas::from_resident_frame(previous);
                canvas.blend_frame(&frame,"normal",cancelled)?;
                current=next;contributed=true;
                crate::profile_capture::count("Region native ordered 3D stages",1);
            }
            Stage::LevelsAdjustment(layer,generation)=>{
                // Keep original authored target/time for effect sampling; the
                // resident backdrop is only the current original-coordinate
                // ROI (+ existing halo). Reuse the exact native adjustment
                // chain, HDR/precision boundaries and native opacity blend.
                // Registry shader snapshots are immutable within a generation;
                // if reconfigured, fail closed instead of publishing pixels.
                if region_levels_adjustment_generation(doc,layer)!=Some(generation){return Err(unsupported("Native Levels package changed during Region preparation"));}
                apply_adjustment(doc,&mut canvas,layer,time,RenderTarget::full(c),cancelled)?;
                if crate::plugin_api::external_effect_generation()!=Some(generation){return Err(unsupported("Native Levels package changed during Region evaluation"));}
                contributed=true;
                crate::profile_capture::count("Region native pointwise Levels adjustment stages",1);
                let [w,h]=current.extent();
                crate::profile_capture::count("Region native pointwise Levels adjustment pixels",u64::from(w)*u64::from(h));
            }
            Stage::Density(layer)=>{
                let effect_time=layer.render_time.unwrap_or(time);
                let fx=layer.effects.iter().find(|e|e.enabled).ok_or_else(||unsupported("Missing Density stage"))?;
                let fx=crate::node_graph::scale_effect_to_target(fx.clone(),RenderTarget::full(c),effect_time);
                let fx=crate::effects::animated(&fx,effect_time);
                let [w,h]=current.extent();
                let blank=crate::gpu_compositor::GpuCanvas::new(w,h,effect_time,depth,hdr)?.finish()?;
                let frame=crate::volume::render_region(doc,&fx,&blank,current,cancelled)?;
                canvas.blend_frame(&frame,&layer.blend,cancelled)?;
                contributed=true;
            }
            Stage::Gradient(layer)=>{
                let full=gpu_layer_frame_depth(doc,layer,time,0,RenderTarget::full(c),cancelled)?
                    .ok_or_else(||unsupported("Native independent Gradient source unavailable"))?;
                let roi=crate::region_render::text_crop(&full,current,cancelled)?;
                canvas.blend_frame(&roi,&layer.blend,cancelled)?;
                crate::profile_capture::count("Region independent Gradient source pixels",u64::from(c.width)*u64::from(c.height));
                contributed=true;
            }
            Stage::Overlay(layer)=>{
                if !blend_simple_affine_layer_at(doc,layer,time,&mut canvas,Some(current),cancelled)?{
                    // Existing native text rendering has domain-local antialiasing
                    // and layout; retain its full-domain isolated source, never
                    // a full-composition or full native 3D render/crop fallback.
                    let text=layer.source.as_ref().and_then(|id|doc.assets.iter().find(|a|&a.id==id)).is_some_and(|a|a.kind=="text");
                    if !text{return Err(unsupported("This 2D overlay has no qualified native region route"));}
                    let full=gpu_layer_frame_depth(doc,layer,time,0,RenderTarget::full(c),cancelled)?
                        .ok_or_else(||unsupported("Native text overlay is unavailable"))?;
                    let roi=crate::region_render::text_crop(&full,current,cancelled)?;
                    canvas.blend_frame(&roi,&layer.blend,cancelled)?;
                }
                contributed=true;
                crate::profile_capture::count("Region native ordered 2D stages",1);
            }
        }
    }
    debug_assert_eq!(current,region);
    check_cancelled(cancelled)?;
    canvas.finish()
}
/// Render a composition at a real reduced pixel extent for Studio preview.
/// Source documents and authored coordinates remain unchanged. Supported
/// nested compositions receive the same target divisor during traversal.
pub fn at_time_gpu_preview_cancelable(
    doc: &Document,
    time: Time,
    divisor: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    doc.validate()?;
    crate::missing_effects::require_available(doc)?;
    crate::gpu_scene::with_native_atlas_pressure_retry(doc,time,crate::gpu_scene::AtlasDemandRequest::Preview(divisor),cancelled,||with_validated_material_source(doc,||crate::scene_render_settings::preview(|| at_time_gpu_preview_depth_inner_cancelable(doc,time,0,divisor,cancelled))))
}

/// Viewer-only reporting for Layout's ordinary native preview route. The
/// same scope records successful depth clipping and explicit omissions.
pub fn at_time_gpu_preview_with_fog_report(doc:&Document,time:Time,divisor:u32,cancelled:&dyn Fn()->bool)
    ->Result<(crate::gpu_frame::GpuFrame,FogReviewStats)>{
    let (result,stats)=crate::gpu_preview_depth::measure(||at_time_gpu_preview_cancelable(doc,time,divisor,cancelled));
    result.map(|frame|(frame,stats))
}

/// Explicit moving Layout preview only. Reuse independent native review
/// raster (unchanged authored camera/world/volume/material domain) instead
/// of rendering the full authored scene and then box-resampling it.
/// Ordinary parked Layout, exact Preview, Final, accepted evidence and
/// export never enter this route.
pub fn at_time_gpu_layout_motion_preview_cancelable(doc:&Document,time:Time,divisor:u32,cancelled:&dyn Fn()->bool)
    ->Result<(crate::gpu_frame::GpuFrame,FastReviewRasterWork)>{
    if !crate::scene_render_settings::layout_motion_raster_requested(doc)||!matches!(divisor,2|4){
        return Err(error("INVALID_ARGUMENTS","layoutMotion","Request explicit moving Layout with Half or Quarter resolution"));
    }
    check_cancelled(cancelled)?;
    {
        let _timing=crate::profile_capture::scope("Layout motion / exact document validation");
        doc.validate()?;
    }
    {
        let _timing=crate::profile_capture::scope("Layout motion / missing effects inventory");
        crate::missing_effects::require_available(doc)?;
    }
    // Match ordinary preview's guide and solo transforms before admission.
    // A different work-copy gets its own validation; identical immutable
    // author input keeps the already-established validation witness.
    let _scope_timing=crate::profile_capture::scope("Layout motion / total native envelope");
    let production=crate::guide_layer::production(doc);
    let production_doc=production.as_ref().unwrap_or(doc);
    let solo=evaluate::solo_render_scope(production_doc);
    let selected=solo.as_ref().unwrap_or(production_doc);
    let time=time.validated()?;
    if time.num<0||!time.compare(selected.composition().duration).is_lt(){
        return Err(error("TIME_OUT_OF_RANGE","time","composition range is [0,duration)"));
    }
    let target=RenderTarget::for_composition(selected.composition(),divisor)?;
    let admitted={
        let _timing=crate::profile_capture::scope("Layout motion / scoped native eligibility");
        crate::scene_render_settings::preview(||layout_motion_native_admitted(selected,time,target))
    };
    if admitted {
        if !std::ptr::eq(doc,selected){
            let _timing=crate::profile_capture::scope("Layout motion / transformed document validation");
            selected.validate()?;
        }
        struct Restore(Option<FastReviewRasterWork>);
        impl Drop for Restore{fn drop(&mut self){FAST_REVIEW_WORK.with(|s|s.set(self.0));}}
        let _restore=Restore(FAST_REVIEW_WORK.with(|s|s.replace(Some(FastReviewRasterWork::default()))));
        let (frame,fog)=crate::scene_stage_cache::with_shared_bvh(true,||
            crate::gpu_scene::with_native_atlas_pressure_retry(doc,time,crate::gpu_scene::AtlasDemandRequest::FastReview(divisor),cancelled,||{
                // Count only successful attempt, not any failed pressure retry.
                FAST_REVIEW_WORK.with(|s|s.set(Some(FastReviewRasterWork::default())));
                let (result,fog)=crate::gpu_preview_depth::measure(||
                    with_validated_material_source(selected,||crate::scene_render_settings::preview(||fast_review_ordered_scene(selected,time,0,target,cancelled))));
                result.map(|frame|(frame,fog))
            }))?;
        let mut work=FAST_REVIEW_WORK.with(|s|s.get()).unwrap_or_default();work.fog=fog;
        if [frame.width(),frame.height()]!=target.extent||work.native_scene_groups==0{
            return Err(error("RENDER_FAILED","layoutMotion","Expected actual reduced native scene raster"));
        }
        crate::profile_capture::count("Layout motion native reduced raster groups",work.native_scene_groups);
        crate::profile_capture::count("Layout motion native raster pixels",work.native_scene_pixels);
        crate::profile_capture::count("Layout motion full-raster fallback count",work.full_raster_fallbacks);
        return Ok((frame,work));
    }
    // Explicit ordinary fallback, already fully validated with identical
    // source pointer. No alternate lighting/effect semantics or revalidation.
    let (result,fog)=crate::gpu_preview_depth::measure(||
        crate::gpu_scene::with_native_atlas_pressure_retry(doc,time,crate::gpu_scene::AtlasDemandRequest::Preview(divisor),cancelled,||
            with_validated_material_source(doc,||crate::scene_render_settings::preview(||at_time_gpu_preview_depth_inner_cancelable(doc,time,0,divisor,cancelled)))));
    let frame=result?;
    crate::profile_capture::count("Layout motion ordinary-route fallback count",1);
    Ok((frame,FastReviewRasterWork{full_raster_fallbacks:1,fog,..Default::default()}))
}
fn layout_motion_native_admitted(doc:&Document,time:Time,target:RenderTarget)->bool{
    if !crate::scene_render_settings::layout_motion_raster_requested(doc)
        ||crate::scene_render_settings::wireframe_requested(doc)
        // Contact AO radius is pixel-domain; until target-domain semantics
        // are explicitly qualified, retain exact ordinary contact AO.
        ||crate::scene_render_settings::layout_contact_active(doc).is_some()
        ||!fast_review_scene_admitted(doc,time,target){return false;}
    doc.composition().layers.iter().all(|l|{
        if l.scene_3d||l.camera.is_some()||l.light.is_some()||l.kind=="null"||!evaluate::layer_active(l,time){return true;}
        // The existing real native mixed city path: independent Gradient
        // and Density3D carrier (Fog off or existing approximate depth Fog).
        // Other authored 2D stages stay on explicit full-raster fallback.
        region_gradient_layer(doc,l)||region_density_layer(doc,l)
    })
}

/// Explicit Hardware Shader viewport/inspection. Native reduced groups use
/// existing fast-review raster route; the returned work records refusals to
/// reduce. A Full request uses the native full raster with hardware passes.
/// This accepts only an explicit disposable Hardware request; all ordinary
/// shaded/Final/export functions retain their own established behavior.
pub fn at_time_gpu_hardware_preview_cancelable(doc:&Document,time:Time,divisor:u32,cancelled:&dyn Fn()->bool)->Result<(crate::gpu_frame::GpuFrame,FastReviewRasterWork)>{
    if crate::scene_render_settings::hardware_requested(doc).is_none(){return Err(error("INVALID_ARGUMENTS","hardwareShader","Request Hardware Shader on a disposable viewer document"))}
    let (result,fog)=crate::gpu_preview_depth::measure(||match divisor {
        1=>at_time_gpu_preview_cancelable(doc,time,1,cancelled).map(|f|(f,FastReviewRasterWork::default())),
        2|4=>at_time_gpu_fast_review_cancelable(doc,time,divisor,cancelled),
        _=>Err(error("INVALID_ARGUMENTS","hardwareShader","Use Full/Half/Quarter")),
    });
    result.map(|(frame,mut work)|{work.fog=fog;(frame,work)})
}

/// Explicit artist/assistant interactive preview. No silent full-raster/box
/// fallback and no change to ordinary authored Preview or Final. Use exactly
/// the existing native Auto projected raster with the authored Preview pass
/// settings (only raster scale differs). Refuse nonqualified scenes before
/// dispatch; the actual projected route checks the same production/solo scope.
pub fn at_time_gpu_interactive_preview_cancelable(doc:&Document,time:Time,divisor:u32,cancelled:&dyn Fn()->bool)->Result<crate::gpu_frame::GpuFrame>{
    check_cancelled(cancelled)?;doc.validate()?;crate::missing_effects::require_available(doc)?;
    if crate::caustic_scope::effective(doc){return Err(error("UNSUPPORTED_INTERACTIVE_PREVIEW","composition","Water Caustics uses ordinary native preview, not the adaptive projected route"));}
    if !matches!(divisor,2|4){return Err(error("INVALID_ARGUMENTS","divisor","Interactive native preview uses Half (2) or Quarter (4)"));}
    let production=crate::guide_layer::production(doc);let clean=production.as_ref().unwrap_or(doc);
    let solo=evaluate::solo_render_scope(clean);let eligible=solo.as_ref().unwrap_or(clean);
    if crate::project_color::active(eligible)||!adaptive_native_3d_supported(eligible){return Err(error("UNSUPPORTED_INTERACTIVE_PREVIEW","composition","Native reduced interactive projection is unavailable for this scene; request an exact ordinary preview explicitly"));}
    let mut work=clean.clone();request_adaptive_native_viewport(&mut work);work.validate()?;
    let target=RenderTarget::for_composition(work.composition(),divisor)?;
    // An explicit Interactive render may reuse the bounded exact geometry
    // BVH across render workers and light-only edits; per-frame material,
    // light packets and ray shading remain freshly evaluated. The tree
    // witness compares every world-position bit and never caches radiance.
    let frame=crate::scene_stage_cache::with_shared_bvh(true,||crate::gpu_scene::with_native_atlas_pressure_retry(&work,time,crate::gpu_scene::AtlasDemandRequest::Interactive(divisor),cancelled,||with_validated_material_source(&work,||crate::scene_render_settings::preview(||at_time_gpu_preview_depth_inner_cancelable_live(&work,time,0,divisor,cancelled)))))?;
    if [frame.width(),frame.height()]!=target.extent{return Err(error("RENDER_FAILED","preview","Interactive native projection returned unexpected raster extent"));}
    Ok(frame)
}

/// Explicit non-evidence review target. Scoped synchronously to an assistant
/// look-development request and its recursive child/shutter sample renders.
/// Ordinary Preview, Viewer-authored evidence, Final and export never opt in.
pub use crate::gpu_preview_depth::FogReviewStats;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all="camelCase")]
pub struct FastReviewRasterWork {
    pub native_scene_groups: u64,
    pub native_scene_pixels: u64,
    pub full_raster_fallbacks: u64,
    pub fog:FogReviewStats,
}
thread_local! {
    static FAST_REVIEW_WORK: std::cell::Cell<Option<FastReviewRasterWork>> = const { std::cell::Cell::new(None) };
}
fn fast_review_active() -> bool { FAST_REVIEW_WORK.with(|v|v.get().is_some()) }
fn fast_review_note(f:impl FnOnce(&mut FastReviewRasterWork)) {
    FAST_REVIEW_WORK.with(|v|if let Some(mut stats)=v.get(){f(&mut stats);v.set(Some(stats));});
}
pub fn at_time_gpu_fast_review_cancelable(doc:&Document,time:Time,divisor:u32,cancelled:&dyn Fn()->bool)
    -> Result<(crate::gpu_frame::GpuFrame,FastReviewRasterWork)> {
    if !matches!(divisor,2|4){return Err(error("INVALID_ARGUMENTS","fastReview","Native fast review requires Half or Quarter"));}
    check_cancelled(cancelled)?;
    struct Restore(Option<FastReviewRasterWork>);
    impl Drop for Restore {fn drop(&mut self){FAST_REVIEW_WORK.with(|v|v.set(self.0));}}
    let _restore=Restore(FAST_REVIEW_WORK.with(|v|v.replace(Some(FastReviewRasterWork::default()))));
    doc.validate()?;crate::missing_effects::require_available(doc)?;
    let frame=crate::scene_stage_cache::with_shared_bvh(true,||
        crate::gpu_scene::with_native_atlas_pressure_retry(doc,time,crate::gpu_scene::AtlasDemandRequest::FastReview(divisor),cancelled,||
            with_validated_material_source(doc,||crate::scene_render_settings::preview(||at_time_gpu_preview_depth_inner_cancelable(doc,time,0,divisor,cancelled)))))?;
    let stats=FAST_REVIEW_WORK.with(|v|v.get()).unwrap_or_default();
    if [frame.width(),frame.height()]!=RenderTarget::for_composition(doc.composition(),divisor)?.extent{return Err(error("RENDER_FAILED","fastReview","Unexpected output extent"));}
    Ok((frame,stats))
}
fn fast_review_scene_admitted(doc:&Document,time:Time,target:RenderTarget)->bool{
    // Native scene projector is isotropic. For odd canvases use ordinary
    // exact reduction rather than changing the last row/column coverage.
    target.divisor>1&&target.authored.iter().all(|v|v%target.divisor==0)
        &&!crate::project_color::active(doc)&&!crate::caustic_scope::effective(doc)
        &&!crate::caustic_scope::active()&&!crate::render_3d_image::has_binding(doc)
        &&viewport_projection(doc).is_none()
        &&crate::scene_render_settings::effective_lens(doc,time).is_ok_and(|l|l.radius==0.)
        &&!crate::node_graph::active(doc)&&!crate::motion_blur::active(doc)
        &&!crate::modifiers::active(doc)
        &&doc.composition().layers.iter().any(|l|l.scene_3d&&l.visible&&l.camera.is_none()&&l.light.is_none()&&(l.kind!="null"||crate::mograph3d::generator(l)))
        &&doc.composition().layers.iter().all(|l|{
            if !l.scene_3d||l.camera.is_some()||l.light.is_some()||(l.kind=="null"&&!crate::mograph3d::generator(l)) {return true}
            if !(evaluate::layer_active(l,time)||(crate::mograph3d::generator(l)&&evaluate::layer_enabled(l,time))){return true}
            // Preserve complete contiguous groups. Unqualified isolated 3D
            // source/matte/effect paths take the original ordinary route.
            l.blend=="normal"&&l.matte.is_none()&&l.effects.iter().all(|e|!e.enabled)
                &&l.masks.is_empty()&&l.edge_feather==0.
                &&crate::gpu_scene::eligible_with_background(doc,&[l])
        })
}
fn fast_review_ordered_scene(doc:&Document,time:Time,nesting:usize,target:RenderTarget,cancelled:&dyn Fn()->bool)->Result<crate::gpu_frame::GpuFrame>{
    let composition=doc.composition();
    let mut canvas=crate::gpu_compositor::GpuCanvas::new(target.extent[0],target.extent[1],time,crate::precision::depth(doc) as u8,crate::precision::hdr(doc))?;
    let mut group=Vec::new();
    let mut fog_order=crate::gpu_preview_depth::Ordered::default();
    let flush=|group:&mut Vec<&crate::document::Layer>,canvas:&mut crate::gpu_compositor::GpuCanvas,fog_order:&mut crate::gpu_preview_depth::Ordered,next_fog:bool|->Result<()> {
        if group.is_empty(){return Ok(())}
        check_cancelled(cancelled)?;
        let background={let _timing=crate::profile_capture::scope("Fast target / resident backdrop snapshot");canvas.snapshot_for_scene()?};
        // Match the same ordered native group and preserve every light,
        // material provider, offscreen blocker, and reflection participant.
        // The group raster extent is passed independently from the authored
        // document. All material providers, Volume workflow validation,
        // camera/parent transforms and nested sources retain their full
        // authored dimensions. No projected project clone can go invalid.
        let frame=fog_order.group(doc,time,target.extent,next_fog,||crate::scene3d::render_fast_review_scene_group(doc,group,time,nesting,&background,target,cancelled))?;
        {let _timing=crate::profile_capture::scope("Fast target / native scene composite");canvas.blend_frame(&frame,"normal",cancelled)?;}
        fast_review_note(|s|{s.native_scene_groups+=1;s.native_scene_pixels+=u64::from(target.extent[0])*u64::from(target.extent[1]);});
        crate::profile_capture::count("Fast review native projected scene group",1);
        crate::profile_capture::count("Fast review native scene raster pixels",u64::from(target.extent[0])*u64::from(target.extent[1]));
        group.clear();
        Ok(())
    };
    for id in &composition.layer_order{
        check_cancelled(cancelled)?;
        let layer=composition.layers.iter().find(|l|&l.id==id).ok_or_else(||error("INVALID_DOCUMENT",id,"layer order references no layer"))?;
        if layer.camera.is_some()||layer.scene_3d&&(layer.light.is_some()||(layer.kind=="null"&&!crate::mograph3d::generator(layer))){continue;}
        let active=evaluate::layer_active(layer,time)||(crate::mograph3d::generator(layer)&&evaluate::layer_enabled(layer,time));
        if layer.scene_3d {
            if !active{continue;}
            group.push(layer);
            continue;
        }
        flush(&mut group,&mut canvas,&mut fog_order,active&&crate::gpu_preview_depth::fog_layer(layer))?;
        if !active||layer.light.is_some()||layer.kind=="null"{continue;}
        let _fog_scope=fog_order.layer(doc,layer,time,target.extent);
        if layer.kind=="adjustment"{apply_adjustment(doc,&mut canvas,layer,time,target,cancelled)?;continue;}
        let _timing=crate::profile_capture::scope(if crate::gpu_preview_depth::fog_layer(layer){"Fast target / Density layer"}else{"Fast target / other 2D layer"});
        let (frame,consumed)=gpu_layer_frame_with_matte_target_depth_terminal(doc,layer,time,nesting,target,&mut canvas,cancelled)?;
        if !consumed{
            let frame=frame.ok_or_else(||error("GPU_UNSUPPORTED",&layer.id,"Fast review layer has no resident target stage"))?;
            canvas.blend_frame(&frame,&layer.blend,cancelled)?;
        }
    }
    flush(&mut group,&mut canvas,&mut fog_order,false)?;
    check_cancelled(cancelled)?;
    canvas.finish()
}

/// Render a nested composition into the same preview domain as its parent.
/// The caller supplies the already-admitted nesting depth so child source
/// traversal keeps the normal recursion bound while avoiding a full-size
/// intermediate for supported graph and canonical-stack compositions.
fn at_time_gpu_preview_depth_inner_cancelable(
    doc: &Document,
    time: Time,
    nesting_depth: usize,
    divisor: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    let production=crate::guide_layer::production(doc);
    let doc=production.as_ref().unwrap_or(doc);
    if crate::project_color::active(doc){
        if crate::caustic_scope::effective(doc){return Err(error("CAUSTIC_PROTOTYPE_REFUSED","composition","Water Caustics not qualified with alternate project color pipeline"));}
        let target=RenderTarget::for_composition(doc.composition(),divisor)?;
        fast_review_note(|s|if divisor>1{s.full_raster_fallbacks+=1});
        let frame=crate::project_color::render_gpu(doc,time,nesting_depth,cancelled)?;
        return crate::gpu_resample::resize_box(&frame,target.extent[0],target.extent[1],cancelled);
    }
    check_cancelled(cancelled)?;
    let live=||at_time_gpu_preview_depth_inner_cancelable_live(doc,time,nesting_depth,divisor,cancelled);
    // Keep ordinary exact Preview cache identities distinct from explicitly
    // reduced look development. Preserve caustic scope admission below.
    if fast_review_active()&&!crate::caustic_scope::active()&&!crate::caustic_scope::effective(doc)&&divisor>1{return live();}
    if crate::caustic_scope::active(){return live();}
    if crate::caustic_scope::effective(doc){return crate::caustic_scope::with_authored(doc,time,nesting_depth,live);}
    if crate::scene_render_settings::volume_preview_mode(doc)==Some(true){return live()}
    if crate::render_3d_image::has_binding(doc)||crate::gpu_local_raster::explicit_diagnostic()||crate::gpu_local_raster::forced_refusal()||nesting_depth>=8||!matches!(divisor,2|4|8){return live()}
    crate::atmos_cache::cached_frame(doc,time,divisor,live)
}

fn at_time_gpu_preview_depth_inner_cancelable_live(
    doc: &Document,
    time: Time,
    nesting_depth: usize,
    divisor: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    check_cancelled(cancelled)?;
    let solo_scope = evaluate::solo_render_scope(doc);
    let doc = solo_scope.as_ref().unwrap_or(doc);
    if nesting_depth >= 8 {
        return Err(error("LIMIT_EXCEEDED", "composition", "nesting limit"));
    }
    let time = time.validated()?;
    if time.num < 0 || !time.compare(doc.composition().duration).is_lt() {
        return Err(error(
            "TIME_OUT_OF_RANGE",
            "time",
            "composition range is [0,duration)",
        ));
    }
    let target = RenderTarget::for_composition(doc.composition(), divisor)?;
    if target.divisor == 1 {
        return at_time_gpu_depth_inner_cancelable(doc, time, nesting_depth, cancelled);
    }
    if fast_review_active()&&!crate::motion_blur::active(doc)&&!crate::node_graph::active(doc)
        &&doc.composition().layers.iter().any(|l|l.scene_3d&&l.visible&&l.camera.is_none()&&l.light.is_none()&&l.kind!="null") {
        // Expand scalar transforms in the authored document BEFORE any raster
        // projection. Volume packets, source effect pixels and time retain
        // the original world scale/focal geometry.
        let expanded=if crate::modifiers::active(doc){Some(crate::modifiers::expand(doc,time)?)}else{None};
        let authored=expanded.as_ref().unwrap_or(doc);
        check_cancelled(cancelled)?;
        if fast_review_scene_admitted(authored,time,target){
            authored.validate()?;
            return with_validated_material_source(authored,||fast_review_ordered_scene(authored,time,nesting_depth,target,cancelled));
        }
    }
    // Only a disposable Auto viewport work-copy asks for the true reduced
    // native projection. Manual preview and authored/final behavior retain
    // their exact established full/box-resampled path. Projected documents
    // keep original world-space camera size/focal via viewport_projection.
    if doc.extensions.get(ADAPTIVE_NATIVE_VIEWPORT).and_then(|v|v.as_str())==Some(doc.composition().id.as_str()) {
        if adaptive_native_3d_supported(doc) {
            crate::profile_capture::count("3D adaptive native reduced projection requests",1);
            let projected=viewport_projected_document(doc,[0.,0.],1./target.divisor as f64,target.extent)?;
            let cap=match doc.extensions.get(ORDERED_GPU_BINS_DIAGNOSTIC){
                Some(v)=>v.as_u64().and_then(|n|u32::try_from(n).ok()),
                // Actual Auto reduced previews opt into qualified fully-front
                // GPU source-face projection; noneligible groups keep CPU
                // packets and omit the GPU bin dispatch entirely.
                None=>Some(0x80000000),
            };
            // viewport_projected_document validates its exact immutable result
            // before returning it. Scope that witness to this borrowed draw;
            // solo/expanded clones still require their own full validation.
            let draw=||with_validated_material_source(&projected,||with_ordered_gpu_bins(cap,||at_time_gpu_depth_inner_cancelable(&projected,time,nesting_depth,cancelled)));
            let result=draw();
            // A default local-source resource/ABI refusal must not leave
            // old world normals in a retained local template. Replan the
            // entire same reduced native GPU frame with legacy world keys.
            // Forced diagnostics never hide failure, cancellation/device
            // errors are not retried, no software/CPU pixel fallback.
            if !crate::gpu_local_raster::explicit_diagnostic()
                && result.as_ref().is_err_and(|e|e.code==crate::gpu_local_raster::UNAVAILABLE){
                check_cancelled(cancelled)?;
                crate::profile_capture::count("3D local instance compatibility fallback",1);
                return crate::gpu_local_raster::diagnostic(false,draw);
            }
            return result;
        }
        crate::profile_capture::count("Adaptive full-render compatibility fallback",1);
    }
    if crate::motion_blur::active(doc) {
        at_time_gpu_motion_blur_target(doc, time, nesting_depth, target, cancelled)
    } else if crate::node_graph::active(doc) {
        crate::node_graph::render_gpu_target_cancelable(doc, time, nesting_depth, target, cancelled)
    } else if crate::modifiers::active(doc)
        && !doc.composition().layers.iter().any(|layer| {
            layer.scene_3d
                && layer.visible
                && (evaluate::layer_active(layer, time) || (crate::mograph3d::generator(layer) && evaluate::layer_enabled(layer,time)))
                && layer.camera.is_none()
                && layer.light.is_none()
        })
    {
        // Modifier expansion is scalar geometry work. Expand the immutable
        // authored document at the requested time, then keep the same target
        // domain and nesting depth for the resident render.
        let expanded = crate::modifiers::expand(doc, time)?;
        check_cancelled(cancelled)?;
        if crate::modifiers::active(&expanded) {
            return Err(error(
                "INVALID_MODIFIER",
                &doc.composition().id,
                "modifier expansion did not consume the active stack",
            ));
        }
        at_time_gpu_preview_depth_inner_cancelable(
            &expanded,
            time,
            nesting_depth,
            target.divisor,
            cancelled,
        )
    } else if let Some(scoped) = crate::node_graph::canonical_preview_document(doc)? {
        crate::node_graph::render_gpu_target_cancelable(
            &scoped,
            time,
            nesting_depth,
            target,
            cancelled,
        )
    } else {
        // 3D scenes and unsupported effect families still require their
        // authored-resolution path until those geometry/worker stages accept
        // an explicit target domain.
        fast_review_note(|s|s.full_raster_fallbacks+=1);
        let full = at_time_gpu_depth_inner_cancelable(doc, time, nesting_depth, cancelled)?;
        crate::gpu_resample::resize_box(&full, target.extent[0], target.extent[1], cancelled)
    }
}

/// Render mask coverage independently of the color backdrop, preserving the
/// adjustment's own authored layer-space transform, including parent and
/// time-evaluated mask tracks. All coverage remains GPU resident.
fn adjustment_mask_coverage(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    target: RenderTarget,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    let world = crate::parenting::world(doc, layer, time)?;
    let target_world = scale_world_for_target(world, target);
    let masks = crate::mask_animation::evaluated_masks(layer, time)?;
    let scale = target.pixel_control_scale();
    let entries: Vec<_> = crate::mask_animation::render_order(&masks).map(|mask|
        crate::gpu_mask_stack::MaskStackEntry {
            shape: &mask.shape,
            inverted: mask.inverted,
            expansion: mask.expansion * scale,
            feather: if mask.feather_y.is_some() {mask.feather*target.axis_pixel_control_scale()[0]} else {mask.feather*scale},
            feather_y: mask.feather_y.map(|v|v*target.axis_pixel_control_scale()[1]),
            opacity: mask.opacity,
            mode: crate::gpu_mask_stack::MaskCombineMode::from_mask(mask),
        }).collect();
    // Generate a white full-target template; the ordered mask stack itself
    // rasterizes the adjustment's transformed rectangular footprint. This
    // avoids squaring the footprint's antialiased edge coverage.
    let white = crate::gpu_compositor::solid_color_source_frame(
        [1.;4], 1., time, 32, crate::precision::hdr(doc), cancelled)?;
    let coverage_template = crate::gpu_compositor::render_source_layer_frame(
        &white,
        crate::gpu_compositor::SourceLayerRenderParams {
            width: target.extent[0],
            height: target.extent[1],
            inverse: [1.,0.,0.,1.,0.,0.],
            local_size: target.extent.map(f64::from),
            opacity: 1.,
            time,
            depth: 32,
            hdr: crate::precision::hdr(doc),
            cancelled,
        },
    )?;
    crate::gpu_mask_stack::apply_ordered_mask_stack(
        &coverage_template, None, layer.size, target_world, &entries, cancelled,
    )
}

fn apply_adjustment(
    doc: &Document,
    canvas: &mut crate::gpu_compositor::GpuCanvas,
    layer: &crate::document::Layer,
    time: Time,
    target: RenderTarget,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    let opacity = evaluate::layer_values(layer, time)?.1;
    let time = layer.render_time.unwrap_or(time);
    let effects: Vec<_> = layer
        .effects
        .iter()
        .filter(|effect| effect.enabled)
        .map(|effect| crate::node_graph::scale_effect_to_target(effect.clone(), target, time))
        .collect();
    if opacity <= 0. || effects.is_empty() {
        return Ok(());
    }
    let backdrop = canvas.snapshot_for_scene()?;
    let adjusted = crate::gpu_effects::apply_chain_frame(
        &backdrop,
        &effects,
        backdrop.hdr(),
        u32::from(backdrop.depth()),
        cancelled,
    )?
    .0;
    let result = if layer.masks.iter().any(|m| m.enabled) {
        let mask = adjustment_mask_coverage(doc, layer, time, target, cancelled)?;
        crate::gpu_graph_ops::mix_masked_adjustment(&backdrop, &adjusted, &mask, opacity as f32, cancelled)?
    } else if opacity >= 1. {
        adjusted
    } else {
        crate::gpu_graph_ops::mix_adjustment(&backdrop, &adjusted, opacity as f32, cancelled)?
    };
    *canvas = crate::gpu_compositor::GpuCanvas::from_resident_frame(result);
    Ok(())
}

pub(crate) fn at_time_gpu_depth_cancelable(
    doc: &Document,
    time: Time,
    nesting_depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    doc.validate()?;
    with_validated_material_source(doc,||at_time_gpu_depth_inner_cancelable(doc, time, nesting_depth, cancelled))
}

/// Render a prevalidated internal document whose active composition may be
/// intentionally isolated by layer order (for example, a material recipe).
/// This keeps the same strict GPU-only execution path while avoiding a second
/// whole-document validation that rejects those temporary internal views.
fn at_time_gpu_depth_inner_cancelable(
    doc: &Document,
    time: Time,
    nesting_depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    let production=crate::guide_layer::production(doc);
    let doc=production.as_ref().unwrap_or(doc);
    if crate::project_color::active(doc){if crate::caustic_scope::effective(doc){return Err(error("CAUSTIC_PROTOTYPE_REFUSED","composition","Water Caustics not qualified with alternate project color pipeline"));}return crate::project_color::render_gpu(doc,time,nesting_depth,cancelled);}
    check_cancelled(cancelled)?;
    let live=||at_time_gpu_depth_inner_cancelable_live(doc,time,nesting_depth,cancelled);
    if crate::caustic_scope::active(){return live();}
    if crate::caustic_scope::effective(doc){return crate::caustic_scope::with_authored(doc,time,nesting_depth,live);}
    if nesting_depth>=8{return live()}
    if crate::scene_render_settings::volume_preview_mode(doc)==Some(true){return live()}
    if crate::render_3d_image::has_binding(doc){return live()}
    crate::atmos_cache::cached_frame(doc,time,1,live)
}

fn at_time_gpu_depth_inner_cancelable_live(
    doc: &Document,
    time: Time,
    nesting_depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    check_cancelled(cancelled)?;
    let solo_scope = evaluate::solo_render_scope(doc);
    let doc = solo_scope.as_ref().unwrap_or(doc);
    let gpu_context = crate::gpu_context::shared()
        .map_err(|message| error("GPU_UNAVAILABLE", "render", &message))?;
    gpu_context
        .ensure_healthy()
        .map_err(|message| error("GPU_DEVICE_ERROR", "render", &message))?;
    if nesting_depth >= 8 {
        return Err(error("LIMIT_EXCEEDED", "composition", "nesting limit"));
    }
    let time = time.validated()?;
    let composition = doc.composition();
    if time.num < 0 || !time.compare(composition.duration).is_lt() {
        return Err(error(
            "TIME_OUT_OF_RANGE",
            "time",
            "composition range is [0,duration)",
        ));
    }
    if crate::motion_blur::active(doc) {
        return at_time_gpu_motion_blur(doc, time, nesting_depth, cancelled);
    }
    if crate::node_graph::active(doc) {
        return crate::node_graph::render_gpu_cancelable(doc, time, nesting_depth, cancelled);
    }
    if crate::modifiers::active(doc) {
        // Modifier expansion changes only bounded scalar geometry/transform
        // packets. Feed the expanded immutable view back through the same
        // resident renderer; authored documents and cache keys remain intact.
        let expanded = crate::modifiers::expand(doc, time)?;
        check_cancelled(cancelled)?;
        if crate::modifiers::active(&expanded) {
            return Err(error(
                "INVALID_MODIFIER",
                &composition.id,
                "modifier expansion did not consume the active stack",
            ));
        }
        return at_time_gpu_depth_inner_cancelable(&expanded, time, nesting_depth, cancelled);
    }
    let working_depth = crate::precision::depth(doc) as u8;
    let hdr = crate::precision::hdr(doc);
    let mut canvas = crate::gpu_compositor::GpuCanvas::new(
        composition.width,
        composition.height,
        time,
        working_depth,
        hdr,
    )?;
    let mut scene_group = Vec::new();
    let mut fog_order=crate::gpu_preview_depth::Ordered::default();
    let extent=[composition.width,composition.height];
    for id in &composition.layer_order {
        check_cancelled(cancelled)?;
        let layer = composition
            .layers
            .iter()
            .find(|layer| &layer.id == id)
            .ok_or_else(|| error("INVALID_DOCUMENT", id, "layer order references no layer"))?;
        // Cameras are global view controls. Ordinary layers separate adjacent
        // 3D scene groups even when inactive; scene lights and nulls remain controls.
        if layer.camera.is_some() {
            continue;
        }
        if layer.scene_3d && (layer.light.is_some() || (layer.kind == "null" && !crate::mograph3d::generator(layer))) {
            continue;
        }
        let layer_active = evaluate::layer_active(layer, time) || (crate::mograph3d::generator(layer) && evaluate::layer_enabled(layer,time));
        if layer.scene_3d && !layer_active {
            continue;
        }
        if layer.scene_3d
            && layer.blend == "normal"
            && crate::gpu_scene::eligible_with_background(doc, &[layer])
        {
            scene_group.push(layer);
            continue;
        }
        if !scene_group.is_empty() {
            let background = canvas.snapshot_for_scene()?;
            let frame = fog_order.group(doc,time,extent,layer_active&&crate::gpu_preview_depth::fog_layer(layer),||crate::scene3d::render_gpu_frame_with_background_cancelable(
                doc,&scene_group,time,nesting_depth,&background,cancelled,
            ))?;
            canvas.blend_frame(&frame, "normal", cancelled)?;
            scene_group.clear();
        }
        if !layer_active || layer.light.is_some() || layer.kind == "null" {
            continue;
        }
        let _fog_scope=fog_order.layer(doc,layer,time,extent);
        if layer.kind == "adjustment" {
            apply_adjustment(
                doc,
                &mut canvas,
                layer,
                time,
                RenderTarget::full(composition),
                cancelled,
            )?;
            continue;
        }
        if blend_simple_affine_layer(doc, layer, time, &mut canvas, cancelled)? {
            continue;
        }
        let terminal_result = if layer.matte.is_none() {
            Some(gpu_layer_frame_depth_inner(
                doc,
                layer,
                time,
                nesting_depth,
                RenderTarget::full(doc.composition()),
                cancelled,
                Some(&mut canvas),
            )?)
        } else {
            None
        };
        let terminal_consumed = if let Some((frame, consumed)) = terminal_result {
            if consumed {
                true
            } else if let Some(frame) = frame {
                canvas.blend_frame(&frame, &layer.blend, cancelled)?;
                true
            } else {
                false
            }
        } else {
            false
        };
        if !terminal_consumed {
            if let Some(frame) =
                gpu_layer_frame_with_matte_depth(doc, layer, time, nesting_depth, cancelled)?
            {
                canvas.blend_frame(&frame, &layer.blend, cancelled)?;
            } else {
                return Err(error(
                    "GPU_UNSUPPORTED",
                    &layer.id,
                    "layer source, masks, path, 3D, or enabled effects have no resident GPU stage",
                ));
            }
        }
    }
    if !scene_group.is_empty() {
        let background = canvas.snapshot_for_scene()?;
        let frame = crate::scene3d::render_gpu_frame_with_background_cancelable(
            doc,
            &scene_group,
            time,
            nesting_depth,
            &background,
            cancelled,
        )?;
        canvas.blend_frame(&frame, "normal", cancelled)?;
    }
    check_cancelled(cancelled)?;
    canvas.finish()
}

/// Fuse source affine sampling and the canvas blend for simple color sources.
/// This deliberately excludes all pixel stages that need to observe the
/// transformed layer frame; those continue through the established pipeline.
fn blend_simple_affine_layer(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    canvas: &mut crate::gpu_compositor::GpuCanvas,
    cancelled: &dyn Fn() -> bool,
) -> Result<bool> {
    blend_simple_affine_layer_at(doc,layer,time,canvas,None,cancelled)
}
fn blend_simple_affine_layer_at(
    doc:&Document,layer:&crate::document::Layer,time:Time,canvas:&mut crate::gpu_compositor::GpuCanvas,
    region:Option<crate::region_render::RegionRect>,cancelled:&dyn Fn()->bool
)->Result<bool>{
    #[cfg(test)]
    if std::env::var_os("AFS_AFFINE_BENCH_ROUTE").as_deref() == Some(std::ffi::OsStr::new("legacy"))
    {
        return Ok(false);
    }
    if crate::render_3d_image::for_layer(doc,&doc.composition().id,&layer.id).is_some(){return Ok(false);}
    if layer.scene_3d
        || layer.camera.is_some()
        || layer.light.is_some()
        || layer.matte.is_some()
        || crate::roto::attached(doc, layer)
        || layer.shape.is_some()
        || !layer.masks.is_empty()
        || !layer.modifiers.is_empty()
        || layer.effects.iter().any(|effect| effect.enabled)
    {
        return Ok(false);
    }
    let asset = layer
        .source
        .as_deref()
        .and_then(|asset_id| doc.assets.iter().find(|asset| asset.id == asset_id));
    if layer.source.as_deref().is_some_and(|source_id| {
        doc.compositions
            .iter()
            .any(|composition| composition.id == source_id)
    }) || (layer.source.is_some() && asset.is_none())
    {
        return Ok(false);
    }
    let solid = asset.map_or(layer.kind == "solid", |asset| {
        asset.kind == "solid"
            && asset.path_geometry.is_none()
            && asset.primitive.is_none()
            && asset.shape.is_none()
    });
    if !solid
        && !asset.is_some_and(|asset| {
            asset.kind == "image"
                && asset.path_geometry.is_none()
                && asset.primitive.is_none()
                && asset.shape.is_none()
        })
    {
        return Ok(false);
    }
    let effect_time = layer.render_time.unwrap_or(time);
    let source_time = evaluate::source_time(layer, effect_time)?;
    let depth = crate::precision::depth(doc) as u8;
    let hdr = crate::precision::hdr(doc);
    let (local_size, color) = evaluate::source_material(doc, layer);
    let opacity = evaluate::layer_values(layer, effect_time)?.1;
    let world = crate::parenting::world(doc, layer, effect_time)?;
    let inverse = crate::parenting::inverse(world)?;

    let (source, blend_opacity) = if solid {
        // Keep the old scalar-multiplication order. The source generator
        // computes color * (alpha * layer_opacity), then the affine stage
        // applies an opacity of one.
        (
            std::sync::Arc::new(crate::gpu_compositor::solid_color_source_frame(
                color,
                opacity,
                source_time,
                depth,
                hdr,
                cancelled,
            )?),
            1.0,
        )
    } else {
        let asset = asset.expect("image source was checked above");
        let Some(path) = asset.path.as_deref() else {
            return Ok(false);
        };
        let extension = std::path::Path::new(path)
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !matches!(
            extension.as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "tif" | "tiff" | "bmp" | "webp" | "exr"
        ) {
            return Ok(false);
        }
        let (decoded, key) = crate::source_color::decode_for_item(doc, asset, cancelled)?;
        (
            crate::gpu_media::upload_static_legacy_thumbnail_cached(
                &key,
                &decoded,
                source_time,
                depth,
                hdr,
            )?,
            opacity,
        )
    };
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            &layer.id,
            "render canceled before affine blend",
        ));
    }
    canvas.blend_affine_frame_at(&source,inverse,local_size,blend_opacity,&layer.blend,region,cancelled)?;
    #[cfg(test)]
    AFFINE_BLEND_ROUTE_LAYERS.with(|layers| layers.borrow_mut().push(layer.id.clone()));
    Ok(true)
}

fn at_time_gpu_layer_subset_motion_blur(
    doc: &Document,
    layer_ids: &[String],
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    let composition = doc.composition();
    let count = composition.motion_blur.samples as usize;
    if count == 0 || count > 32 {
        return Err(error(
            "INVALID_VALUE",
            &composition.id,
            "motion blur sample count is outside the supported GPU budget",
        ));
    }
    let exposure = composition.motion_blur.shutter_angle / 360. / composition.fps.seconds();
    let mut sample = doc.clone();
    sample.composition_mut().motion_blur.enabled = false;
    for layer in &mut sample.composition_mut().layers {
        if !layer.motion_blur && layer.camera.is_none() {
            layer.render_time = Some(time);
        }
    }
    let context = crate::gpu_context::shared()
        .map_err(|message| error("GPU_UNAVAILABLE", "motion-blur", &message))?;
    let mut average = crate::gpu_sample_accum::Shutter::new(
        context,
        composition.width,
        composition.height,
        time,
        crate::precision::depth(doc) as u8,
        crate::precision::hdr(doc),
        count,
    )?;
    for index in 0..count {
        check_cancelled(cancelled)?;
        let seconds = (time.seconds() + ((index as f64 + 0.5) / count as f64 - 0.5) * exposure)
            .clamp(0., (composition.duration.seconds() - 1e-6).max(0.));
        let sample_time = Time::new((seconds * 1_000_000.0).round() as i64, 1_000_000)?;
        let frame = at_time_gpu_layer_subset_prevalidated_cancelable(
            &sample,
            layer_ids,
            sample_time,
            depth,
            cancelled,
        )?;
        average.push(&frame, cancelled)?;
    }
    check_cancelled(cancelled)?;
    average.finish(cancelled)
}

/// Render selected layers from a fully validated document while retaining its
/// full composition as camera, light, parenting, and material context. This is
/// used by internal material recipe evaluation after `editor::instance`; it
/// does not mutate the document or relax public render validation.
pub(crate) fn at_time_gpu_layer_subset_cancelable(
    doc: &Document,
    layer_ids: &[String],
    time: Time,
    nesting_depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    doc.validate()?;
    if layer_ids.is_empty() || layer_ids.len() > crate::document::MAX_LAYERS {
        return Err(error(
            "INVALID_REFERENCE",
            "layers",
            "GPU layer subset must contain 1..=MAX_LAYERS authored layer IDs",
        ));
    }
    at_time_gpu_layer_subset_prevalidated_cancelable(doc, layer_ids, time, nesting_depth, cancelled)
}

/// Inner selected-layer renderer for the already validated authored snapshot
/// and its bounded modifier-expanded views. The outer API performs full public
/// document validation once; revalidating an expanded view would incorrectly
/// apply an authored-layer cap to generated instances.
pub(crate) fn at_time_gpu_layer_subset_prevalidated_cancelable(
    doc: &Document,
    layer_ids: &[String],
    time: Time,
    nesting_depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    crate::project_color::refuse_unqualified(doc,"at_time_gpu_layer_subset_prevalidated_cancelable")?;
    check_cancelled(cancelled)?;
    if nesting_depth >= 8 {
        return Err(error("LIMIT_EXCEEDED", "composition", "nesting limit"));
    }
    if layer_ids.is_empty() || layer_ids.len() > crate::document::MAX_LAYERS + 256 {
        return Err(error(
            "INVALID_REFERENCE",
            "layers",
            "GPU layer subset exceeds authored layer plus bounded non-mesh expansion capacity",
        ));
    }
    let unique = layer_ids.iter().collect::<std::collections::BTreeSet<_>>();
    if unique.len() != layer_ids.len() {
        return Err(error(
            "INVALID_REFERENCE",
            "layers",
            "GPU layer subset contains duplicate IDs",
        ));
    }
    let time = time.validated()?;
    let composition = doc.composition();
    if time.num < 0 || !time.compare(composition.duration).is_lt() {
        return Err(error(
            "TIME_OUT_OF_RANGE",
            "time",
            "composition range is [0,duration)",
        ));
    }
    let selected = layer_ids
        .iter()
        .map(|id| {
            composition
                .layers
                .iter()
                .find(|layer| &layer.id == id)
                .ok_or_else(|| error("INVALID_REFERENCE", id, "selected layer does not exist"))
        })
        .collect::<Result<Vec<_>>>()?;
    if crate::motion_blur::active(doc)
        && selected
            .iter()
            .any(|layer| layer.motion_blur && composition.motion_blur.enabled)
    {
        return at_time_gpu_layer_subset_motion_blur(
            doc,
            layer_ids,
            time,
            nesting_depth,
            cancelled,
        );
    }
    if selected.iter().any(|layer| !layer.modifiers.is_empty() && !crate::mograph3d::generator(layer)) {
        let (expanded, provenance) = crate::modifiers::expand_with_provenance(doc, time)?;
        let mut expanded_ids = Vec::new();
        for id in layer_ids {
            let instances = provenance.get(id).ok_or_else(|| {
                error(
                    "INVALID_MODIFIER",
                    id,
                    "selected layer expansion lost its source provenance",
                )
            })?;
            expanded_ids.extend(instances.iter().cloned());
        }
        if expanded_ids.is_empty() {
            return Err(error(
                "INVALID_MODIFIER",
                "layers",
                "selected layer expansion produced no instances",
            ));
        }
        return at_time_gpu_layer_subset_prevalidated_cancelable(
            &expanded,
            &expanded_ids,
            time,
            nesting_depth,
            cancelled,
        );
    }
    let gpu_context = crate::gpu_context::shared()
        .map_err(|message| error("GPU_UNAVAILABLE", "render", &message))?;
    gpu_context
        .ensure_healthy()
        .map_err(|message| error("GPU_DEVICE_ERROR", "render", &message))?;
    let mut canvas = crate::gpu_compositor::GpuCanvas::new(
        composition.width,
        composition.height,
        time,
        crate::precision::depth(doc) as u8,
        crate::precision::hdr(doc),
    )?;
    let mut scene_group = Vec::new();
    for layer in selected {
        check_cancelled(cancelled)?;
        // Cameras are global view controls. Ordinary layers separate adjacent
        // 3D scene groups even when inactive; scene lights and nulls remain controls.
        if layer.camera.is_some() {
            continue;
        }
        if layer.scene_3d && (layer.light.is_some() || (layer.kind == "null" && !crate::mograph3d::generator(layer))) {
            continue;
        }
        let layer_active = evaluate::layer_active(layer, time) || (crate::mograph3d::generator(layer) && evaluate::layer_enabled(layer,time));
        if layer.scene_3d && !layer_active {
            continue;
        }
        if layer.scene_3d
            && layer.blend == "normal"
            && crate::gpu_scene::eligible_with_background(doc, &[layer])
        {
            scene_group.push(layer);
            continue;
        }
        if !scene_group.is_empty() {
            let background = canvas.snapshot_for_scene()?;
            let frame = crate::scene3d::render_gpu_frame_with_background_cancelable(
                doc,
                &scene_group,
                time,
                nesting_depth,
                &background,
                cancelled,
            )?;
            canvas.blend_frame(&frame, "normal", cancelled)?;
            scene_group.clear();
        }
        if !layer_active || layer.light.is_some() || layer.kind == "null" {
            continue;
        }
        if layer.kind == "adjustment" {
            apply_adjustment(
                doc,
                &mut canvas,
                layer,
                time,
                RenderTarget::full(composition),
                cancelled,
            )?;
            continue;
        }
        if blend_simple_affine_layer(doc, layer, time, &mut canvas, cancelled)? {
            continue;
        }
        let terminal_result = if layer.matte.is_none() {
            Some(gpu_layer_frame_depth_inner(
                doc,
                layer,
                time,
                nesting_depth,
                RenderTarget::full(doc.composition()),
                cancelled,
                Some(&mut canvas),
            )?)
        } else {
            None
        };
        let terminal_consumed = if let Some((frame, consumed)) = terminal_result {
            if consumed {
                true
            } else if let Some(frame) = frame {
                canvas.blend_frame(&frame, &layer.blend, cancelled)?;
                true
            } else {
                false
            }
        } else {
            false
        };
        if !terminal_consumed {
            if let Some(frame) =
                gpu_layer_frame_with_matte_depth(doc, layer, time, nesting_depth, cancelled)?
            {
                canvas.blend_frame(&frame, &layer.blend, cancelled)?;
            } else {
                return Err(error(
                "GPU_UNSUPPORTED",
                &layer.id,
                "selected layer source, masks, path, 3D, or enabled effects have no resident GPU stage",
            ));
            }
        }
    }
    if !scene_group.is_empty() {
        let background = canvas.snapshot_for_scene()?;
        let frame = crate::scene3d::render_gpu_frame_with_background_cancelable(
            doc,
            &scene_group,
            time,
            nesting_depth,
            &background,
            cancelled,
        )?;
        canvas.blend_frame(&frame, "normal", cancelled)?;
    }
    check_cancelled(cancelled)?;
    canvas.finish()
}

#[cfg(test)]
mod gpu_layer_subset_validation_tests {
    use super::{
        at_time_gpu_layer_subset_cancelable, at_time_gpu_preview_cancelable, CpuPixelPathCounters,
        RenderTarget,
    };
    use crate::{document::Time, editor};

    #[test]
    fn gpu_layer_subset_rejects_invalid_documents_duplicate_and_missing_ids_before_gpu_setup() {
        let doc = editor::blank();
        let layer_id = doc.composition().layers[0].id.clone();
        let time = Time::new(0, 1).unwrap();

        let duplicate = vec![layer_id.clone(), layer_id.clone()];
        let error = at_time_gpu_layer_subset_cancelable(&doc, &duplicate, time, 0, &|| false)
            .err()
            .expect("duplicate subset IDs must be rejected");
        assert_eq!(error.code, "INVALID_REFERENCE");

        let missing = vec!["missing-layer".to_owned()];
        let error = at_time_gpu_layer_subset_cancelable(&doc, &missing, time, 0, &|| false)
            .err()
            .expect("missing subset IDs must be rejected");
        assert_eq!(error.code, "INVALID_REFERENCE");

        let mut invalid = doc;
        invalid.composition_mut().layer_order.clear();
        let selected = vec![layer_id];
        let error = at_time_gpu_layer_subset_cancelable(&invalid, &selected, time, 0, &|| false)
            .err()
            .expect("malformed input documents must be rejected before selecting a subset");
        assert_eq!(error.code, "INVALID_REFERENCE");
        assert_eq!(error.path, "layerOrder");
    }

    #[test]
    #[ignore = "requires native GPU; checks selected modifier provenance with parent, camera, and light context"]
    fn native_gpu_layer_subset_preserves_expanded_source_and_scene_context() -> crate::Result<()> {
        use crate::{
            document::Time,
            modifiers::{self, Modifier},
            parenting, scene3d,
            scene_lights::{self, Kind},
            session::Session,
        };

        let mut doc = editor::blank();
        doc.composition_mut().width = 64;
        doc.composition_mut().height = 48;
        let selected_id = doc.composition().layer_order[0].clone();
        {
            let layer = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == selected_id)
                .unwrap();
            layer.position = [8.0, 9.0];
            layer.size = [12.0, 10.0];
            layer.color_linear = [0.7, 0.2, 0.1, 0.8];
        }
        let (parent_id, commands) = editor::duplicate(&doc, &selected_id).unwrap();
        let mut session = Session::new(doc).unwrap();
        session.apply(session.revision(), &commands).unwrap();
        doc = parenting::assign(
            &session.snapshot().document,
            &selected_id,
            Some(&parent_id),
            Time::new(0, 1).unwrap(),
        )
        .unwrap();
        let mut array = Modifier::new("array", "subset-array".into());
        array.copies = 3;
        array.values.insert("x".into(), 14.0);
        doc.composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == selected_id)
            .unwrap()
            .modifiers
            .push(array);
        crate::editor::feature(&mut doc, "layer-modifiers.v1");
        let (doc, camera_id) = scene3d::create_camera(&doc).unwrap();
        let (doc, light_id) = scene_lights::create(&doc, Kind::Directional).unwrap();
        doc.validate().unwrap();

        let time = Time::new(1, 2).unwrap();
        let (expanded, provenance) = modifiers::expand_with_provenance(&doc, time).unwrap();
        let instances = provenance.get(&selected_id).unwrap();
        assert_eq!(instances.len(), 3);
        assert!(expanded
            .composition()
            .layers
            .iter()
            .any(|layer| layer.id == camera_id));
        assert!(expanded
            .composition()
            .layers
            .iter()
            .any(|layer| layer.id == light_id));
        assert!(expanded
            .composition()
            .layers
            .iter()
            .any(|layer| layer.id == parent_id));
        assert_eq!(
            doc.composition()
                .layers
                .iter()
                .find(|layer| layer.id == selected_id)
                .unwrap()
                .modifiers
                .len(),
            1
        );

        let actual = at_time_gpu_layer_subset_cancelable(
            &doc,
            std::slice::from_ref(&selected_id),
            time,
            0,
            &|| false,
        )?
        .readback_image()?;
        let expected =
            at_time_gpu_layer_subset_cancelable(&expanded, instances, time, 0, &|| false)?
                .readback_image()?;
        assert_eq!((actual.width, actual.height, actual.time), (64, 48, time));
        assert_eq!(actual.pixels, expected.pixels);
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; keeps the authored 256-layer cap distinct from bounded modifier expansion"]
    fn native_gpu_layer_subset_renders_maximum_admitted_modifier_expansion() -> crate::Result<()> {
        use crate::{document::Time, modifiers::Modifier};

        let mut doc = editor::blank();
        doc.composition_mut().width = 16;
        doc.composition_mut().height = 12;
        let source = doc.composition().layers[0].clone();
        let mut selected_ids = Vec::new();
        for index in 0..4 {
            let mut layer = source.clone();
            layer.id = if index == 0 {
                source.id.clone()
            } else {
                format!("subset-large-array-{index}")
            };
            layer.name = format!("Bounded array {index}");
            layer.position = [1.0 + index as f64 * 2.0, 2.0];
            layer.size = [1.0, 1.0];
            let mut array = Modifier::new("array", format!("large-array-{index}"));
            array.copies = 64;
            array.values.insert("x".into(), 1.0);
            layer.modifiers = vec![array];
            selected_ids.push(layer.id.clone());
            if index == 0 {
                doc.composition_mut().layers[0] = layer;
            } else {
                doc.composition_mut().layer_order.push(layer.id.clone());
                doc.composition_mut().layers.push(layer);
            }
        }
        crate::editor::feature(&mut doc, "layer-modifiers.v1");
        // Four authored layers remain well below MAX_LAYERS and expand to the
        // existing public maximum of 256 evaluated instances.
        doc.validate()?;
        let (expanded, provenance) =
            crate::modifiers::expand_with_provenance(&doc, Time::new(0, 1)?)?;
        assert_eq!(expanded.composition().layers.len(), 256);
        let expanded_ids = selected_ids
            .iter()
            .flat_map(|id| provenance.get(id).into_iter().flatten().cloned())
            .collect::<Vec<_>>();
        assert_eq!(expanded_ids.len(), 256);

        let time = Time::new(1, 2)?;
        let subset = at_time_gpu_layer_subset_cancelable(&doc, &selected_ids, time, 0, &|| false)?
            .readback_image()?;
        let full =
            crate::render::at_time_gpu_cancelable(&doc, time, &|| false)?.readback_image()?;
        assert_eq!((subset.width, subset.height, subset.time), (16, 12, time));
        for (index, (actual, expected)) in subset.pixels.iter().zip(&full.pixels).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() <= 2.0e-5,
                    "pixel {index}, channel {channel}: subset {} != full {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; checks selected motion blur samples and nonblurred render-time clocks"]
    fn native_gpu_layer_subset_motion_blur_matches_full_compositor() -> crate::Result<()> {
        use crate::{document::Time, modifiers::Modifier, session::Session};

        let mut doc = editor::blank();
        doc.composition_mut().width = 24;
        doc.composition_mut().height = 16;
        let moving_id = doc.composition().layer_order[0].clone();
        {
            let composition = doc.composition_mut();
            composition.layers.retain(|layer| layer.id == moving_id);
            composition.layer_order = vec![moving_id.clone()];
            composition.motion_blur.enabled = true;
            composition.motion_blur.samples = 4;
            composition.motion_blur.shutter_angle = 240.0;
            let moving = &mut composition.layers[0];
            moving.motion_blur = true;
            moving.size = [5.0, 5.0];
            moving.tracks = vec![crate::document::Track {
                property: "position".into(),
                interpolation: "linear".into(),
                keys: vec![
                    crate::document::Key {
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!([2.0, 4.0]),
                        tangents: None,
                    },
                    crate::document::Key {
                        time: Time::new(1, 1).unwrap(),
                        value: serde_json::json!([15.0, 4.0]),
                        tangents: None,
                    },
                ],
            }];
            let mut array = Modifier::new("array", "blur-array".into());
            array.copies = 2;
            array.values.insert("x".into(), 6.0);
            moving.modifiers.push(array);
        }
        crate::editor::feature(&mut doc, "motion-blur.v1");
        crate::editor::feature(&mut doc, "layer-modifiers.v1");

        // Add a selected, nonblurred layer with its own clocked opacity. It must
        // remain fixed at the requested frame across the moving layer's samples.
        let (static_id, commands) = editor::duplicate(&doc, &moving_id).unwrap();
        let mut session = Session::new(doc).unwrap();
        session.apply(session.revision(), &commands).unwrap();
        doc = session.snapshot().document;
        {
            let static_layer = doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == static_id)
                .unwrap();
            static_layer.motion_blur = false;
            static_layer.modifiers.clear();
            static_layer.position = [3.0, 9.0];
            static_layer.size = [4.0, 4.0];
            static_layer.opacity = 0.4;
            static_layer.tracks = vec![crate::document::Track {
                property: "opacity".into(),
                interpolation: "linear".into(),
                keys: vec![
                    crate::document::Key {
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!(0.1),
                        tangents: None,
                    },
                    crate::document::Key {
                        time: Time::new(1, 1).unwrap(),
                        value: serde_json::json!(0.9),
                        tangents: None,
                    },
                ],
            }];
        }
        doc.validate().unwrap();
        let time = Time::new(1, 2).unwrap();
        let full =
            crate::render::at_time_gpu_cancelable(&doc, time, &|| false)?.readback_image()?;
        let selected_ids = vec![moving_id, static_id];
        let subset = at_time_gpu_layer_subset_cancelable(&doc, &selected_ids, time, 0, &|| false)?
            .readback_image()?;
        assert_eq!((subset.width, subset.height, subset.time), (24, 16, time));
        for (index, (actual, expected)) in subset.pixels.iter().zip(&full.pixels).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() <= 2.0e-5,
                    "pixel {index}, channel {channel}: subset {} != full {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; validates odd-extent motion-blur previews against scalar sample math"]
    fn native_motion_blur_preview_renders_temporal_samples_at_half_and_quarter_extent(
    ) -> crate::Result<()> {
        use crate::document::{Key, LayerTiming, Time, Track};

        let mut doc = editor::blank();
        let base_id = doc.composition().layer_order[0].clone();
        let foreground_id = editor::unique_layer_id(&doc);
        {
            let composition = doc.composition_mut();
            composition.width = 17;
            composition.height = 11;
            composition.layers.retain(|layer| layer.id == base_id);
            composition.layer_order = vec![base_id.clone()];
            composition.motion_blur.enabled = true;
            composition.motion_blur.samples = 4;
            composition.motion_blur.shutter_angle = 360.0;

            let background = &mut composition.layers[0];
            background.position = [0.0, 0.0];
            background.size = [17.0, 11.0];
            background.color_linear = [0.0, 0.0, 1.0, 1.0];
            background.opacity = 0.4;
            background.motion_blur = false;
            background.tracks = vec![Track {
                property: "opacity".into(),
                interpolation: "linear".into(),
                keys: vec![
                    Key {
                        time: Time::new(0, 1)?,
                        value: serde_json::json!(0.2),
                        tangents: None,
                    },
                    Key {
                        time: Time::new(1, 1)?,
                        value: serde_json::json!(0.8),
                        tangents: None,
                    },
                ],
            }];

            let mut foreground = background.clone();
            foreground.id = foreground_id.clone();
            foreground.name = "Motion blurred red foreground".into();
            foreground.color_linear = [1.0, 0.0, 0.0, 1.0];
            foreground.size = [6.0, 4.0];
            foreground.position = [1.0, 3.0];
            foreground.opacity = 0.9;
            foreground.motion_blur = true;
            foreground.timing = Some(LayerTiming {
                start: Time::new(0, 1)?,
                in_point: Time::new(49, 100)?,
                out_point: Time::new(51, 100)?,
            });
            foreground.tracks = vec![
                Track {
                    property: "position".into(),
                    interpolation: "linear".into(),
                    keys: vec![
                        Key {
                            time: Time::new(0, 1)?,
                            value: serde_json::json!([1.0, 3.0]),
                            tangents: None,
                        },
                        Key {
                            time: Time::new(1, 1)?,
                            value: serde_json::json!([12.0, 6.0]),
                            tangents: None,
                        },
                    ],
                },
                Track {
                    property: "opacity".into(),
                    interpolation: "linear".into(),
                    keys: vec![
                        Key {
                            time: Time::new(0, 1)?,
                            value: serde_json::json!(0.2),
                            tangents: None,
                        },
                        Key {
                            time: Time::new(1, 1)?,
                            value: serde_json::json!(0.8),
                            tangents: None,
                        },
                    ],
                },
            ];
            composition.layers.push(foreground);
            composition.layer_order.push(foreground_id.clone());
        }
        crate::editor::feature(&mut doc, "motion-blur.v1");
        crate::editor::feature(&mut doc, "layer-timing.v1");
        doc.validate()?;
        let serialized = doc.serialize()?;
        let requested_time = Time::new(1, 2)?;
        let composition = doc.composition();
        let sample_count = composition.motion_blur.samples as usize;
        let exposure = composition.motion_blur.shutter_angle / 360. / composition.fps.seconds();
        let foreground = composition
            .layers
            .iter()
            .find(|layer| layer.id == foreground_id)
            .unwrap();
        let foreground_size = foreground.size;
        // Independent scalar reference for the authored linear keys; this does
        // not call the renderer's animation/effect evaluator.
        let background_alpha = (0.2 + 0.6 * requested_time.seconds()) as f32;
        crate::render::reset_cpu_pixel_path_counters();
        for divisor in [2, 4] {
            let target = RenderTarget::for_composition(doc.composition(), divisor)?;
            let expected_extent = [
                composition.width.div_ceil(divisor),
                composition.height.div_ceil(divisor),
            ];
            assert_eq!(target.extent, expected_extent);
            crate::gpu_compositor::clear_source_layer_extent_reports();
            let actual = at_time_gpu_preview_cancelable(&doc, requested_time, divisor, &|| false)?
                .readback_image()?;
            assert_eq!(
                (actual.width, actual.height),
                (expected_extent[0], expected_extent[1])
            );
            assert_eq!(actual.role, crate::render::ImageRole::Color);
            assert_eq!(actual.time, requested_time);
            assert!(!actual.pixels.is_empty());
            let (dispatch_extents, dropped) =
                crate::gpu_compositor::take_source_layer_extent_reports();
            assert_eq!(dropped, 0, "bounded source-layer report overflowed");
            // The background contributes all four temporal samples, while
            // the foreground is active for only two because of its in/out
            // timing window.
            assert_eq!(dispatch_extents.len(), 6);
            assert!(dispatch_extents
                .iter()
                .all(|extent| *extent == (expected_extent[0], expected_extent[1])));
            let mut expected_pixels = vec![[0.0f32; 4]; actual.pixels.len()];
            let mut active_samples = 0;
            for index in 0..sample_count {
                let seconds = (requested_time.seconds()
                    + ((index as f64 + 0.5) / sample_count as f64 - 0.5) * exposure)
                    .clamp(0.0, (composition.duration.seconds() - 1e-6).max(0.0));
                let sample_time = Time::new((seconds * 1_000_000.0).round() as i64, 1_000_000)?;
                let sample_seconds = sample_time.seconds();
                let layer_active = (0.49..0.51).contains(&sample_seconds);
                if layer_active {
                    active_samples += 1;
                }
                let position = [1.0 + 11.0 * sample_seconds, 3.0 + 3.0 * sample_seconds];
                let opacity = if layer_active {
                    (0.2 + 0.6 * sample_seconds) as f32
                } else {
                    0.0
                };
                for y in 0..actual.height {
                    for x in 0..actual.width {
                        // Map each reduced target-pixel center independently
                        // into authored coordinates, then apply the rectangle's
                        // exact source-domain coverage at this temporal sample.
                        let authored_x = (f64::from(x) + 0.5) * f64::from(composition.width)
                            / f64::from(expected_extent[0]);
                        let authored_y = (f64::from(y) + 0.5) * f64::from(composition.height)
                            / f64::from(expected_extent[1]);
                        let local_x = authored_x - position[0];
                        let local_y = authored_y - position[1];
                        let covered = (0.0..foreground_size[0]).contains(&local_x)
                            && (0.0..foreground_size[1]).contains(&local_y);
                        let foreground_alpha = if covered { opacity } else { 0.0 };
                        let source_over = [
                            foreground_alpha,
                            0.0,
                            background_alpha * (1.0 - foreground_alpha),
                            foreground_alpha + background_alpha * (1.0 - foreground_alpha),
                        ];
                        let pixel_index = (y * actual.width + x) as usize;
                        for channel in 0..4 {
                            expected_pixels[pixel_index][channel] +=
                                source_over[channel] / sample_count as f32;
                        }
                    }
                }
            }
            assert_eq!(active_samples, 2, "in/out points clip shutter samples");
            let covered_pixels = expected_pixels
                .iter()
                .filter(|pixel| pixel[0] > 1e-4)
                .count();
            assert!(covered_pixels > 0 && covered_pixels < expected_pixels.len());
            for (index, pixel) in actual.pixels.iter().enumerate() {
                let expected = expected_pixels[index];
                for channel in 0..4 {
                    assert!(
                        (pixel[channel] - expected[channel]).abs() < 3.0e-5,
                        "divisor {divisor}, target pixel {index}, channel {channel}: {} != {}",
                        pixel[channel],
                        expected[channel]
                    );
                }
            }
        }
        assert_eq!(
            crate::render::cpu_pixel_path_counters(),
            CpuPixelPathCounters::default()
        );
        assert_eq!(doc.serialize()?, serialized);
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; verifies reduced previews expand 2D modifiers in authored space"]
    fn native_modifier_preview_expands_in_target_domain_and_preserves_document() -> crate::Result<()>
    {
        use std::cell::Cell;

        use crate::document::{Key, Time, Track};
        use crate::modifiers::Modifier;

        let mut doc = editor::blank();
        let base_id = doc.composition().layer_order[0].clone();
        let foreground_id = editor::unique_layer_id(&doc);
        {
            let composition = doc.composition_mut();
            composition.width = 17;
            composition.height = 11;
            let background = &mut composition.layers[0];
            background.position = [0.0, 0.0];
            background.size = [17.0, 11.0];
            background.color_linear = [0.0, 0.0, 1.0, 1.0];
            background.opacity = 0.6;

            let mut foreground = background.clone();
            foreground.id = foreground_id.clone();
            foreground.name = "Clocked modifier source".into();
            foreground.position = [0.0, 0.0];
            foreground.size = [3.0, 3.0];
            foreground.transform.scale = [1.25, 1.0];
            foreground.color_linear = [1.0, 0.0, 0.0, 1.0];
            foreground.opacity = 0.5;
            foreground.tracks = vec![Track {
                property: "opacity".into(),
                interpolation: "linear".into(),
                keys: vec![
                    Key {
                        time: Time::new(0, 1)?,
                        value: serde_json::json!(0.2),
                        tangents: None,
                    },
                    Key {
                        time: Time::new(1, 1)?,
                        value: serde_json::json!(0.8),
                        tangents: None,
                    },
                ],
            }];
            let mut array = Modifier::new("array", "preview-array".into());
            array.copies = 3;
            array.values.insert("x".into(), 6.0);
            foreground.modifiers.push(array);
            composition.layers.push(foreground);
            composition.layer_order.push(foreground_id.clone());
        }
        crate::editor::feature(&mut doc, "layer-modifiers.v1");
        crate::editor::feature(&mut doc, "transform-2d.v1");
        crate::editor::feature(&mut doc, "image-effects.v1");
        doc.validate()?;
        let serialized = doc.serialize()?;
        let requested_time = Time::new(1, 2)?;
        crate::render::reset_cpu_pixel_path_counters();

        let invalid_time = Time::new(-1, 1)?;
        let error = at_time_gpu_preview_cancelable(&doc, invalid_time, 2, &|| false)
            .err()
            .expect("modifier preview must validate time before scalar expansion");
        assert_eq!(error.code, "TIME_OUT_OF_RANGE");
        let invalid_denominator = Time { num: 1, den: 0 };
        let error = at_time_gpu_preview_cancelable(&doc, invalid_denominator, 2, &|| false)
            .err()
            .expect("preview must reject an invalid rational before layer inspection");
        assert_eq!(error.code, "INVALID_TIME");
        let end_time = doc.composition().duration;
        let error = at_time_gpu_preview_cancelable(&doc, end_time, 2, &|| false)
            .err()
            .expect("preview range is end-exclusive");
        assert_eq!(error.code, "TIME_OUT_OF_RANGE");

        let cancellation_polls = Cell::new(0usize);
        let error = at_time_gpu_preview_cancelable(&doc, requested_time, 2, &|| {
            let polls = cancellation_polls.get();
            cancellation_polls.set(polls + 1);
            polls >= 1
        })
        .err()
        .expect("cancellation after scalar modifier expansion must stop rendering");
        assert_eq!(error.code, "RENDER_SUPERSEDED");

        let full_preview =
            at_time_gpu_preview_cancelable(&doc, requested_time, 1, &|| false)?.readback_image()?;
        let full_direct =
            super::at_time_gpu_cancelable(&doc, requested_time, &|| false)?.readback_image()?;
        assert_eq!(
            (
                full_preview.width,
                full_preview.height,
                full_preview.time,
                full_preview.role
            ),
            (17, 11, requested_time, crate::render::ImageRole::Color)
        );
        assert_eq!(full_preview.pixels, full_direct.pixels);

        for (divisor, expected_extent, sample_y, covered_x, gap_x, repeated_x) in
            [(2, [9, 6], 1, 1, 5, 4), (4, [5, 3], 0, 0, 1, 2)]
        {
            let target = RenderTarget::for_composition(doc.composition(), divisor)?;
            assert_eq!(target.extent, expected_extent);
            crate::gpu_compositor::clear_source_layer_extent_reports();
            let image = at_time_gpu_preview_cancelable(&doc, requested_time, divisor, &|| false)?
                .readback_image()?;
            let (dispatch_extents, dropped) =
                crate::gpu_compositor::take_source_layer_extent_reports();
            eprintln!(
                "modifier preview divisor={divisor} extents={dispatch_extents:?} dropped={dropped}"
            );
            assert_eq!(
                (image.width, image.height, image.time),
                (expected_extent[0], expected_extent[1], requested_time)
            );
            assert_eq!(image.role, crate::render::ImageRole::Color);

            let pixel = |x: u32| image.pixels[(sample_y * image.width + x) as usize];
            // Independent TinySkia reference for the rectangle masks attached by
            // modifier expansion. Rasterize at the production 4x mask resolution,
            // then apply the packed coverage downsample rounding before opacity
            // and premultiplied source-over. The ideal continuous area oracle is
            // deliberately not used as the expected value: TinySkia's fixed-point
            // scan conversion defines edge coverage for this renderer.
            use resvg::tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

            let high_width = expected_extent[0] * 4;
            let high_height = expected_extent[1] * 4;
            let sx = f64::from(expected_extent[0]) / 17.0;
            let sy = f64::from(expected_extent[1]) / 11.0;
            let rect = PathBuilder::from_rect(
                resvg::tiny_skia::Rect::from_xywh(0.0, 0.0, 3.0, 3.0).unwrap(),
            );
            let mut reference_coverages = Vec::with_capacity(3);
            for copy in 0..3 {
                let mut pixmap = Pixmap::new(high_width, high_height).unwrap();
                let mut paint = Paint::default();
                paint.set_color_rgba8(255, 255, 255, 255);
                let transform = Transform::from_row(
                    (sx * 1.25 * 4.0) as f32,
                    0.0,
                    0.0,
                    (sy * 4.0) as f32,
                    (f64::from(copy * 6) * sx * 4.0) as f32,
                    0.0,
                );
                pixmap.fill_path(&rect, &paint, FillRule::EvenOdd, transform, None);
                reference_coverages.push(
                    pixmap
                        .data()
                        .chunks_exact(4)
                        .map(|pixel| pixel[3])
                        .collect::<Vec<_>>(),
                );
            }
            let reference_coverage = |copy: usize, x: u32, y: u32| -> u8 {
                let mut sum = 0_u32;
                for dy in 0..4 {
                    for dx in 0..4 {
                        let hx = x * 4 + dx;
                        let hy = y * 4 + dy;
                        sum +=
                            u32::from(reference_coverages[copy][(hy * high_width + hx) as usize]);
                    }
                }
                ((sum + 8) / 16) as u8
            };
            let analytic_pixel = |x: u32, y: u32| -> [f32; 4] {
                let mut dst = [0.0_f64, 0.0, 0.6, 0.6];
                for copy in 0..3 {
                    // This fixture's reduced target uses the trusted constant
                    // 1×1 solid-source route: the authored rectangle mask owns
                    // coverage, including its antialiased fringe outside the
                    // half-open local source bounds. The ordinary 1×1 source
                    // layer test below still asserts the legacy bounds behavior.
                    let coverage = f64::from(reference_coverage(copy, x, y)) / 255.0;
                    let alpha = coverage * 0.5;
                    let source = [alpha, 0.0, 0.0, alpha];
                    for channel in 0..4 {
                        dst[channel] = source[channel] + dst[channel] * (1.0 - alpha);
                    }
                }
                dst.map(|value| value as f32)
            };
            let expanded = crate::modifiers::expand(&doc, requested_time)?;
            for expanded_layer in &expanded.composition().layers {
                if expanded_layer.name == "Clocked modifier source"
                    || expanded_layer.name.starts_with("Clocked modifier source")
                {
                    let evaluated = crate::evaluate::layer_values(expanded_layer, requested_time)?;
                    let material = crate::evaluate::source_material(&expanded, expanded_layer);
                    let world = crate::parenting::world(&expanded, expanded_layer, requested_time)?;
                    let inverse = crate::parenting::inverse(world)?;
                    let target_inverse = super::scale_inverse_for_target(inverse, target);
                    eprintln!(
                        "modifier source id={} name={:?} pos={:?} size={:?} transform={:?} opacity_static={} opacity_eval={} color={:?} material={:?} world={:?} inverse={:?} target_inverse={:?} local_at_sample={:?}",
                        expanded_layer.id,
                        expanded_layer.name,
                        evaluated.0,
                        expanded_layer.size,
                        crate::evaluate::transform(expanded_layer, requested_time)?,
                        expanded_layer.opacity,
                        evaluated.1,
                        expanded_layer.color_linear,
                        material,
                        world,
                        inverse,
                        target_inverse,
                        [
                            target_inverse[0] * (covered_x as f64 + 0.5) + target_inverse[2] * (sample_y as f64 + 0.5) + target_inverse[4],
                            target_inverse[1] * (covered_x as f64 + 0.5) + target_inverse[3] * (sample_y as f64 + 0.5) + target_inverse[5],
                        ],
                    );
                }
            }
            for expanded_layer in expanded
                .composition()
                .layers
                .iter()
                .filter(|layer| layer.name.starts_with("Clocked modifier source"))
            {
                let source_frame = super::gpu_layer_frame_depth(
                    &expanded,
                    expanded_layer,
                    requested_time,
                    0,
                    target,
                    &|| false,
                )?
                .expect("expanded solid must prepare a target source layer");
                let source_image = source_frame.readback_image()?;
                let samples = [covered_x, repeated_x, gap_x]
                    .map(|x| source_image.pixels[(sample_y * source_image.width + x) as usize]);
                eprintln!(
                    "modifier prepared instance id={} pixel samples x=[{covered_x},{repeated_x},{gap_x}] -> {samples:?}",
                    expanded_layer.id
                );
            }
            let full =
                super::at_time_gpu_depth_inner_cancelable(&expanded, requested_time, 0, &|| false)?;
            let manual = crate::gpu_resample::resize_box(
                &full,
                expected_extent[0],
                expected_extent[1],
                &|| false,
            )?
            .readback_image()?;
            eprintln!(
                "modifier preview divisor={divisor} first point ({covered_x},{sample_y}): preview={:?}, manual authored render+resize={:?}, analytic target-area oracle={:?}",
                pixel(covered_x),
                manual.pixels[(sample_y * manual.width + covered_x) as usize],
                analytic_pixel(covered_x, sample_y)
            );
            for x in [covered_x, repeated_x, gap_x] {
                eprintln!(
                    "modifier pixel oracle divisor={divisor} at ({x},{sample_y}): actual={:?}, expected={:?}",
                    pixel(x),
                    analytic_pixel(x, sample_y)
                );
            }
            let close = |actual: [f32; 4], expected: [f32; 4], label: &str| {
                for channel in 0..4 {
                    assert!(
                        (actual[channel] - expected[channel]).abs() < 3.0e-5,
                        "divisor {divisor} {label} channel {channel}: {} != {}",
                        actual[channel],
                        expected[channel]
                    );
                }
            };
            close(
                pixel(covered_x),
                analytic_pixel(covered_x, sample_y),
                "first target-area sample",
            );
            close(
                pixel(repeated_x),
                analytic_pixel(repeated_x, sample_y),
                "repeated target-area sample",
            );
            close(
                pixel(gap_x),
                analytic_pixel(gap_x, sample_y),
                "target-area sample between instance centers",
            );
            if divisor == 2 {
                close(
                    image.pixels[0],
                    [0.5, 0.0, 0.3, 0.8],
                    "fully covered opacity control",
                );
            }

            assert_eq!(dropped, 0);
            assert_eq!(
                dispatch_extents.len(),
                4,
                "background plus three expanded instances"
            );
            assert!(dispatch_extents
                .iter()
                .all(|extent| *extent == (expected_extent[0], expected_extent[1])));
        }

        // A visible 3D visual layer keeps the document on the existing full
        // authored-resolution path even when a separate 2D layer has a modifier.
        let mut three_d_control = doc.clone();
        crate::editor::feature(&mut three_d_control, "scene-3d.v1");
        crate::editor::feature(&mut three_d_control, "object-transform-3d.v1");
        {
            let background = &mut three_d_control.composition_mut().layers[0];
            background.scene_3d = true;
            background.object_transform = Some(Default::default());
        }
        three_d_control.validate()?;
        crate::gpu_compositor::clear_source_layer_extent_reports();
        let three_d_image =
            at_time_gpu_preview_cancelable(&three_d_control, requested_time, 2, &|| false)?
                .readback_image()?;
        assert_eq!((three_d_image.width, three_d_image.height), (9, 6));
        let (three_d_extents, dropped) = crate::gpu_compositor::take_source_layer_extent_reports();
        assert_eq!(dropped, 0);
        assert!(
            three_d_extents.contains(&(17, 11)),
            "3D modifier control must retain authored source extent"
        );

        // A valid Roto Brush layer stays on the full authored-source path for
        // preview. It is an analysis-family effect and this fixture asserts the
        // route/extent, not a typed worker refusal or effect pixels.
        let mut roto_control = doc.clone();
        let roto_layer = &mut roto_control.composition_mut().layers[0];
        roto_layer.effects = vec![crate::effects::default_effect("roto_brush")];
        crate::editor::feature(&mut roto_control, "color-effects.v1");
        crate::editor::feature(&mut roto_control, "image-effects.v1");
        crate::editor::feature(&mut roto_control, "roto-effect.v1");
        roto_control.validate()?;
        crate::gpu_compositor::clear_source_layer_extent_reports();
        let roto_image =
            at_time_gpu_preview_cancelable(&roto_control, requested_time, 2, &|| false)?
                .readback_image()?;
        assert_eq!((roto_image.width, roto_image.height), (9, 6));
        let (roto_extents, dropped) = crate::gpu_compositor::take_source_layer_extent_reports();
        assert_eq!(dropped, 0);
        assert!(
            roto_extents.contains(&(17, 11)),
            "Roto Brush must retain authored source extent during preview"
        );

        assert_eq!(
            crate::render::cpu_pixel_path_counters(),
            CpuPixelPathCounters::default()
        );
        assert_eq!(
            doc.serialize()?,
            serialized,
            "preview must not mutate its source document"
        );
        assert!(doc.composition().layer_order.contains(&base_id));
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; compares reduced solid shape fringe with independent TinySkia coverage"]
    fn native_reduced_solid_shape_fringe_matches_tinyskia_coverage() -> crate::Result<()> {
        use crate::document::Time;
        use crate::modifiers::Modifier;
        use crate::{evaluate, modifiers, parenting};
        use resvg::tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

        let mut doc = editor::blank();
        let foreground_id = editor::unique_layer_id(&doc);
        {
            let composition = doc.composition_mut();
            composition.width = 1920;
            composition.height = 1080;
            let background = &mut composition.layers[0];
            background.position = [0.0, 0.0];
            background.size = [1920.0, 1080.0];
            background.color_linear = [0.025, 0.07, 0.24, 1.0];
            background.opacity = 1.0;

            let mut foreground = background.clone();
            foreground.id = foreground_id;
            foreground.name = "Transformed fringe oracle".into();
            foreground.position = [90.0, 130.0];
            foreground.size = [340.0, 230.0];
            foreground.transform.rotation = 5.5;
            foreground.transform.scale = [1.035, 0.965];
            foreground.color_linear = [0.92, 0.17, 0.035, 0.82];
            foreground.opacity = 0.88;
            let mut array = Modifier::new("array", "fringe-array".into());
            array.copies = 8;
            array.values.insert("x".into(), 220.0);
            array.values.insert("y".into(), 17.0);
            array.values.insert("rotation".into(), 1.1);
            array.values.insert("scale".into(), 0.998);
            array.values.insert("opacity".into(), 0.97);
            foreground.modifiers.push(array);
            composition.layers.push(foreground.clone());
            composition.layer_order.push(foreground.id);
        }
        crate::editor::feature(&mut doc, "layer-modifiers.v1");
        crate::editor::feature(&mut doc, "transform-2d.v1");
        doc.validate()?;
        let before = doc.serialize()?;
        let time = Time::new(1, 2)?;
        let target = RenderTarget::for_composition(doc.composition(), 4)?;
        assert_eq!(target.extent, [480, 270]);
        crate::render::reset_cpu_pixel_path_counters();
        let actual = at_time_gpu_preview_cancelable(&doc, time, 4, &|| false)?.readback_image()?;
        assert_eq!((actual.width, actual.height, actual.time), (480, 270, time));
        assert_eq!(actual.role, crate::render::ImageRole::Color);

        // Independently rasterize each authored rectangle with TinySkia at the
        // renderer's 4x mask resolution. This covers transformed instances rather
        // than deriving coverage from the production GPU mask helper.
        let expanded = modifiers::expand(&doc, time)?;
        let target_scale = target.axis_pixel_control_scale();
        let high_width = target.extent[0] * 4;
        let high_height = target.extent[1] * 4;
        let points = [(35_u32, 89_u32), (63, 64), (0, 0)];
        let mut expected = points.map(|_| {
            let background = &expanded.composition().layers[0];
            let (_, color) = evaluate::material(&expanded, background);
            [color[0], color[1], color[2], color[3]]
        });
        let mut witness_coverage = None;
        for layer in expanded.composition().layers.iter().skip(1) {
            let size = evaluate::material(&expanded, layer).0;
            let world = parenting::world(&expanded, layer, time)?;
            let target_world = [
                world[0] * target_scale[0],
                world[1] * target_scale[0],
                world[2] * target_scale[0],
                world[3] * target_scale[1],
                world[4] * target_scale[1],
                world[5] * target_scale[1],
            ];
            let mut pixmap = Pixmap::new(high_width, high_height).unwrap();
            let mut paint = Paint::default();
            paint.set_color_rgba8(255, 255, 255, 255);
            let transform = Transform::from_row(
                (target_world[0] * 4.0) as f32,
                (target_world[1] * 4.0) as f32,
                (target_world[2] * 4.0) as f32,
                (target_world[3] * 4.0) as f32,
                (target_world[4] * 4.0) as f32,
                (target_world[5] * 4.0) as f32,
            );
            let path = PathBuilder::from_rect(
                resvg::tiny_skia::Rect::from_xywh(0.0, 0.0, size[0] as f32, size[1] as f32)
                    .unwrap(),
            );
            pixmap.fill_path(&path, &paint, FillRule::EvenOdd, transform, None);
            let data = pixmap.data();
            let opacity = evaluate::layer_values(layer, time)?.1;
            let (_, color) = evaluate::material(&expanded, layer);
            for (point_index, &(x, y)) in points.iter().enumerate() {
                let mut sum = 0_u32;
                for dy in 0..4 {
                    for dx in 0..4 {
                        let hx = x * 4 + dx;
                        let hy = y * 4 + dy;
                        sum += u32::from(data[((hy * high_width + hx) * 4 + 3) as usize]);
                    }
                }
                let coverage = ((sum + 8) / 16) as u8;
                if layer.id == "solid-1" && (x, y) == (35, 89) {
                    witness_coverage = Some(coverage);
                }
                // The admitted constant-solid fringe path intentionally lets
                // the shape mask, rather than source-sampling bounds, own coverage.
                let alpha = color[3] * opacity * f64::from(coverage) / 255.0;
                for channel in 0..3 {
                    expected[point_index][channel] =
                        color[channel] * alpha + expected[point_index][channel] * (1.0 - alpha);
                }
                expected[point_index][3] = alpha + expected[point_index][3] * (1.0 - alpha);
            }
        }
        assert_eq!(
            witness_coverage,
            Some(126),
            "TinySkia must reproduce the traced q4 fringe coverage at (35,89)"
        );
        for (point_index, &(x, y)) in points.iter().enumerate() {
            let actual_pixel = actual.pixels[(y * target.extent[0] + x) as usize];
            for channel in 0..4 {
                let expected_channel = expected[point_index][channel] as f32;
                assert!(
                    (actual_pixel[channel] - expected_channel).abs() <= 3.0e-5,
                    "q4 pixel ({x},{y}) channel {channel}: GPU {} != TinySkia source-over {}",
                    actual_pixel[channel],
                    expected_channel
                );
            }
        }
        assert_eq!(
            crate::render::cpu_pixel_path_counters(),
            CpuPixelPathCounters::default()
        );
        assert_eq!(doc.serialize()?, before);
        Ok(())
    }
}

#[cfg(test)]
mod reduced_shape_fringe_precision_tests {
    use super::*;
    use crate::editor;
    use crate::error;

    fn quantize_premultiplied(pixel: &mut [f64; 4], bpc: u32) {
        if bpc == 32 {
            return;
        }
        let levels = if bpc == 8 { 255.0 } else { 65535.0 };
        let old_alpha = pixel[3].clamp(0.0, 1.0);
        let alpha = (old_alpha * levels).round() / levels;
        for value in &mut pixel[..3] {
            let straight = if old_alpha > 0.0 {
                *value / old_alpha
            } else {
                0.0
            };
            *value = (straight.clamp(0.0, 1.0) * levels).round() / levels * alpha;
        }
        pixel[3] = alpha;
    }

    #[test]
    #[ignore = "requires native GPU; checks shaped-solid fringe at each supported working precision"]
    fn native_reduced_solid_shape_fringe_matches_tinyskia_at_supported_precisions(
    ) -> crate::Result<()> {
        use crate::document::{Shape, Time};
        use crate::{evaluate, parenting};
        use resvg::tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};

        for (bpc, hdr_flag) in [(8_u32, false), (16, false), (32, true)] {
            let mut doc = editor::blank();
            let foreground_id = editor::unique_layer_id(&doc);
            {
                let composition = doc.composition_mut();
                composition.width = 96;
                composition.height = 80;
                let background = &mut composition.layers[0];
                background.position = [0.0, 0.0];
                background.size = [96.0, 80.0];
                background.color_linear = [0.0, 0.0, 0.0, 0.0];
                background.opacity = 1.0;

                let mut foreground = background.clone();
                foreground.id = foreground_id;
                foreground.name = format!("{bpc}-bit fringe shape");
                foreground.position = [14.0, 13.0];
                foreground.size = [28.0, 20.0];
                foreground.transform.rotation = 5.5;
                foreground.transform.scale = [1.035, 0.965];
                // Keep authored material in the schema's supported SDR range;
                // 32 bpc still exercises the document's HDR working-mode flag.
                foreground.color_linear = [0.92, 0.17, 0.035, 0.82];
                foreground.opacity = 0.88;
                foreground.shape = Some(Shape {
                    kind: "rectangle".into(),
                    points: vec![[0.0, 0.0], [28.0, 20.0]],
                });
                composition.layers.push(foreground.clone());
                composition.layer_order.push(foreground.id);
            }
            crate::editor::feature(&mut doc, "shape-masks.v1");
            crate::editor::feature(&mut doc, "transform-2d.v1");
            crate::precision::set(&mut doc, bpc)?;
            doc.validate()?;
            let before = doc.serialize()?;
            let time = Time::new(1, 2)?;
            let target = RenderTarget::for_composition(doc.composition(), 4)?;
            let expanded = crate::modifiers::expand(&doc, time)?;
            let layer = expanded
                .composition()
                .layers
                .get(1)
                .ok_or_else(|| error("TEST_ERROR", "fringe", "foreground missing"))?;
            let source_size = evaluate::material(&expanded, layer).0;
            let world = parenting::world(&expanded, layer, time)?;
            let scale = target.axis_pixel_control_scale();
            let target_world = [
                world[0] * scale[0],
                world[1] * scale[1],
                world[2] * scale[0],
                world[3] * scale[1],
                world[4] * scale[0],
                world[5] * scale[1],
            ];
            let high_width = target.extent[0] * 4;
            let high_height = target.extent[1] * 4;
            let mut pixmap = Pixmap::new(high_width, high_height).ok_or_else(|| {
                error("TEST_ERROR", "fringe", "TinySkia pixmap allocation failed")
            })?;
            let mut paint = Paint::default();
            paint.set_color_rgba8(255, 255, 255, 255);
            let path = PathBuilder::from_rect(
                resvg::tiny_skia::Rect::from_xywh(
                    0.0,
                    0.0,
                    source_size[0] as f32,
                    source_size[1] as f32,
                )
                .ok_or_else(|| error("TEST_ERROR", "fringe", "invalid shape bounds"))?,
            );
            let transform = Transform::from_row(
                (target_world[0] * 4.0) as f32,
                (target_world[1] * 4.0) as f32,
                (target_world[2] * 4.0) as f32,
                (target_world[3] * 4.0) as f32,
                (target_world[4] * 4.0) as f32,
                (target_world[5] * 4.0) as f32,
            );
            pixmap.fill_path(&path, &paint, FillRule::EvenOdd, transform, None);
            let mut selected: Option<(u32, u32, u8)> = None;
            for y in 0..target.extent[1] {
                for x in 0..target.extent[0] {
                    let mut sum = 0_u32;
                    for dy in 0..4 {
                        for dx in 0..4 {
                            let hx = x * 4 + dx;
                            let hy = y * 4 + dy;
                            sum +=
                                u32::from(pixmap.data()[((hy * high_width + hx) * 4 + 3) as usize]);
                        }
                    }
                    let coverage = ((sum + 8) / 16) as u8;
                    if (1..255).contains(&coverage)
                        && selected.is_none_or(|(_, _, current)| {
                            i16::from(coverage).abs_diff(128) < i16::from(current).abs_diff(128)
                        })
                    {
                        selected = Some((x, y, coverage));
                    }
                }
            }
            let (x, y, coverage_byte) = selected.ok_or_else(|| {
                error(
                    "TEST_ERROR",
                    "fringe",
                    "TinySkia found no partially covered target pixel",
                )
            })?;
            assert!(
                (1..255).contains(&coverage_byte),
                "fixture witness must remain a true fringe"
            );

            // Validate the independent geometry witness before dispatching GPU work.
            let color = evaluate::material(&expanded, layer).1;
            let opacity = evaluate::layer_values(layer, time)?.1;
            // SOLID_COLOR_WGSL applies layer opacity before the source-layer
            // precision boundary; the independent mask then multiplies and
            // quantizes that premultiplied source before composition.
            let source_alpha = color[3] * opacity;
            let mut expected = [
                color[0] * source_alpha,
                color[1] * source_alpha,
                color[2] * source_alpha,
                source_alpha,
            ];
            quantize_premultiplied(&mut expected, bpc);
            let coverage = f64::from(coverage_byte) / 255.0;
            for value in &mut expected {
                *value *= coverage;
            }
            quantize_premultiplied(&mut expected, bpc);
            // Transparent backdrop source-over leaves the masked contribution;
            // retain the composition precision boundary explicitly.
            quantize_premultiplied(&mut expected, bpc);

            let frame = at_time_gpu_preview_cancelable(&doc, time, 4, &|| false)?;
            frame.wait_for_gpu_completion()?;
            assert_eq!(frame.depth(), bpc as u8);
            assert_eq!(frame.hdr(), hdr_flag);
            let actual = frame.readback_image()?;
            assert_eq!((actual.width, actual.height), (24, 20));
            let actual_pixel = actual.pixels[(y * target.extent[0] + x) as usize];
            for c in 0..4 {
                assert!((f64::from(actual_pixel[c])-expected[c]).abs() <= 3.0e-5,
                    "bpc={bpc} hdr_flag={hdr_flag} q4 pixel=({x},{y}) coverage={coverage_byte}/255 channel={c}: GPU {} != independent TinySkia/precision result {}",
                    actual_pixel[c], expected[c]);
            }
            assert_eq!(
                crate::render::cpu_pixel_path_counters(),
                CpuPixelPathCounters::default()
            );
            assert_eq!(doc.serialize()?, before);
        }
        Ok(())
    }
}

fn at_time_gpu_motion_blur(
    doc: &Document,
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    at_time_gpu_motion_blur_target(
        doc,
        time,
        depth,
        RenderTarget::full(doc.composition()),
        cancelled,
    )
}

fn at_time_gpu_motion_blur_target(
    doc: &Document,
    time: Time,
    depth: usize,
    target: RenderTarget,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    let composition = doc.composition();
    let count = composition.motion_blur.samples as usize;
    if count == 0 || count > 32 {
        return Err(error(
            "INVALID_VALUE",
            &composition.id,
            "motion blur sample count is outside the supported GPU budget",
        ));
    }
    let exposure = composition.motion_blur.shutter_angle / 360. / composition.fps.seconds();
    let time = time.validated()?;
    if time.num < 0 || !time.compare(composition.duration).is_lt() {
        return Err(error(
            "TIME_OUT_OF_RANGE",
            "time",
            "composition range is [0,duration)",
        ));
    }
    let mut sample = doc.clone();
    sample.composition_mut().motion_blur.enabled = false;
    for layer in &mut sample.composition_mut().layers {
        if !layer.motion_blur && layer.camera.is_none() {
            layer.render_time = Some(time);
        }
    }
    let mut average = crate::gpu_sample_accum::Shutter::new(
        crate::gpu_context::shared()
            .map_err(|message| error("GPU_UNAVAILABLE", "motion-blur", &message))?,
        target.extent[0],
        target.extent[1],
        time,
        crate::precision::depth(doc) as u8,
        crate::precision::hdr(doc),
        count,
    )?;
    for index in 0..count {
        check_cancelled(cancelled)?;
        let seconds = (time.seconds() + ((index as f64 + 0.5) / count as f64 - 0.5) * exposure)
            .clamp(0., (composition.duration.seconds() - 1e-6).max(0.));
        let sample_time = Time::new((seconds * 1_000_000.0).round() as i64, 1_000_000)?;
        let frame = at_time_gpu_preview_depth_inner_cancelable(
            &sample,
            sample_time,
            depth,
            target.divisor,
            cancelled,
        )?;
        average.push(&frame, cancelled)?;
    }
    check_cancelled(cancelled)?;
    average.finish(cancelled)
}

pub(crate) fn at_time_inner(doc: &Document, time: Time, depth: usize) -> Result<Image> {
    at_time_inner_cancelable(doc, time, depth, &|| false)
}
pub(crate) fn at_time_inner_cancelable(
    doc: &Document,
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Image> {
    let production=crate::guide_layer::production(doc);
    let doc=production.as_ref().unwrap_or(doc);
    if crate::caustic_scope::effective(doc){return Err(error("GPU_REQUIRED","Water Caustics","Render authored Water Caustics with the resident native GPU renderer"));}
    if crate::project_color::active(doc){return crate::project_color::render_cpu(doc,time,depth,cancelled);}
    if doc.composition().layers.iter().any(crate::text_animation::dynamic) {
        return Err(error("GPU_REQUIRED","Source Text","Render dynamic text using resident outlined text renderer"));
    }
    if doc
        .composition()
        .layers
        .iter()
        .any(|layer| layer.kind == "adjustment")
    {
        return Err(error(
            "GPU_REQUIRED",
            "adjustment layer",
            "Render adjustment layers with the resident GPU compositor",
        ));
    }
    if doc.composition().layers.iter().any(|layer| layer.edge_feather > 0.0) {
        return Err(error(
            "GPU_REQUIRED",
            "shape edge feather",
            "Render shape edge feather with the resident GPU compositor",
        ));
    }
    if doc.composition().layers.iter().any(|l|l.effects.iter().any(|e|e.enabled && e.kind==crate::volume_instance::KIND)){
        return Err(error("GPU_REQUIRED","density_instance","Use the resident GPU compositor to render a shared density field"));
    }
    CPU_REFERENCE_RENDER_CALLS.fetch_add(1, Ordering::Relaxed);
    check_cancelled(cancelled)?;
    let pixels =
        u64::from(doc.composition().width).saturating_mul(u64::from(doc.composition().height));
    if pixels > crate::document::MAX_PIXELS as u64 {
        return Err(error(
            "LIMIT_EXCEEDED",
            &doc.composition().id,
            "CPU reference renderer is limited to 2073600 pixels",
        ));
    }
    let mut image = at_time_unquantized_cancelable(doc, time, depth, cancelled)?;
    check_cancelled(cancelled)?;
    crate::precision::image(doc, &mut image);
    check_cancelled(cancelled)?;
    Ok(image)
}

pub(crate) fn check_cancelled(cancelled: &dyn Fn() -> bool) -> Result<()> {
    if cancelled() {
        Err(error(
            "RENDER_SUPERSEDED",
            "render",
            "render was superseded by newer preview work",
        ))
    } else {
        Ok(())
    }
}

struct ParticleSpriteAtlasRequest<'a> {
    doc: &'a Document,
    target_layer_id: &'a str,
    effect: &'a crate::document::Effect,
    source: &'a crate::document::Composition,
    mode: crate::document::ParticlePrecompFrameMode,
    start_frame: Option<i64>,
    end_frame_exclusive: Option<i64>,
    render_size: [u32; 2],
    time: Time,
    depth: usize,
}

pub(crate) fn is_gpu_particle_effect(effect_kind: &str) -> bool {
    if matches!(effect_kind,"particles3d"|"density3d") {return true;}
    let package_id = crate::plugin_api::external_replacement_for_legacy_effect(effect_kind)
        .unwrap_or(effect_kind);
    crate::plugin_api::external_effect_manifest(package_id)
        .or_else(|| crate::plugin_api::shipped_gpu_effect_manifest(package_id).cloned())
        .filter(|manifest| {
            manifest.implementation.kind == crate::plugin_api::GPU_PARTICLE_RENDER_KIND
        })
        .is_some()
}

pub(crate) fn reject_cpu_frame_worker(effect: &crate::document::Effect) -> Result<()> {
    if is_cpu_frame_worker_effect(effect) {
        Err(error(
            "GPU_IMPLEMENTATION_REQUIRED",
            &effect.kind,
            "external CPU workers are available through the SDK, but are not executed in the frame renderer",
        ))
    } else {
        Ok(())
    }
}

pub(crate) fn is_cpu_frame_worker_effect(effect: &crate::document::Effect) -> bool {
    effect.enabled
        && crate::plugin_api::external_effect_plugins()
            .into_iter()
            .any(|(plugin, _enabled)| {
                plugin.manifest.id == effect.kind
                    && matches!(
                        plugin.manifest.implementation.kind.as_str(),
                        "worker.stdio.v1" | "worker.stdio.persistent.v1"
                    )
            })
}

fn gpu_particle_package_id(effect_kind: &str) -> Option<String> {
    is_gpu_particle_effect(effect_kind).then(|| {
        crate::plugin_api::external_replacement_for_legacy_effect(effect_kind)
            .unwrap_or(effect_kind)
            .to_owned()
    })
}

#[derive(Clone, Debug)]
pub(crate) struct GpuParticleShader {
    pub source: String,
    pub supports_pixel_center_clip_v1: bool,
}

pub(crate) fn gpu_particle_shader(effect_kind: &str) -> Result<Option<GpuParticleShader>> {
    if matches!(effect_kind,"particles3d"|"density3d") {return Ok(Some(GpuParticleShader{source:crate::particles3d::SHADER.into(),supports_pixel_center_clip_v1:false}));}
    let Some(package_id) = gpu_particle_package_id(effect_kind) else {
        return Ok(None);
    };
    let registered = crate::plugin_api::external_effect_plugins()
        .into_iter()
        .find(|(plugin, _)| plugin.manifest.id == package_id);
    let Some((plugin, enabled)) = registered else {
        return Err(error(
            "GPU_PARTICLE_UNAVAILABLE",
            effect_kind,
            "the required GPU particle package is not installed",
        ));
    };
    if !enabled {
        return Err(error(
            "GPU_PARTICLE_UNAVAILABLE",
            effect_kind,
            "the required GPU particle package is not enabled",
        ));
    }
    let supports_pixel_center_clip_v1 = plugin.manifest.capabilities.iter().any(|capability| {
        capability == crate::plugin_api::GPU_PARTICLE_PIXEL_CENTER_CLIP_CAPABILITY
    });
    crate::plugin_api::load_gpu_effect_shader(&plugin)
        .map(|source| {
            Some(GpuParticleShader {
                source,
                supports_pixel_center_clip_v1,
            })
        })
        .map_err(|failure| error("GPU_PARTICLE_PACKAGE", effect_kind, &failure.to_string()))
}

fn validate_particle_clip_shader_capability(
    effect_kind: &str,
    supports_pixel_center_clip_v1: bool,
    instances: &[crate::gpu_particles::ParticleDrawInstance],
) -> Result<()> {
    if !supports_pixel_center_clip_v1
        && instances
            .iter()
            .any(|instance| instance.pixel_center_clip.is_some())
    {
        return Err(error(
            "GPU_PARTICLE_PACKAGE",
            effect_kind,
            "this particle render requires the particle-pixel-center-clip.v1 shader capability; update the enabled GPU particle package",
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_gpu_particle_effect(
    doc: &Document,
    effect: &crate::document::Effect,
    image: &mut Image,
    shader: &str,
    supports_pixel_center_clip_v1: bool,
    particle_sprite: Option<&crate::plugin_api::WorkerSprite>,
    particle_sprite_atlas: Option<&crate::plugin_api::WorkerSpriteAtlas>,
    resolved_positions: Option<&[[f64; 2]]>,
    appearance_samples: Option<&[crate::document::ParticleAppearanceSample]>,
    over_life_samples: Option<&[crate::document::ParticleResolvedAppearanceSample]>,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_particles::ParticleGpuReport> {
    use crate::gpu_particles::{ParticleDrawInstance, ParticleSpriteAtlas};

    check_cancelled(cancelled)?;
    let evaluated = crate::effects::animated(effect, image.time);
    let version = crate::effects::particle_system_version(effect);
    if effect.kind=="density3d" {
        let now=std::time::Instant::now();
        let ctx=crate::gpu_frame::GpuFrame::upload_image(image,crate::precision::depth(doc) as u8,crate::precision::hdr(doc))?;
        *image=crate::volume::render(doc,&evaluated,&ctx,cancelled)?.readback_image()?;
        let size=image.width as u64*image.height as u64*16;
        return Ok(crate::gpu_particles::ParticleGpuReport{effect_id:effect.kind.clone(),effect_passes:1,precision_passes:0,particle_count:0,upload_bytes:size,readback_bytes:size,elapsed_ms:now.elapsed().as_secs_f64()*1000.,adapter:format!("{:?}",ctx.context().adapter_info)});
    }
    if effect.kind=="particles3d" {
        let depth=crate::precision::depth(doc) as u8;
        let frame=crate::gpu_frame::GpuFrame::upload_image(image,depth,crate::precision::hdr(doc))?;
        let draw=crate::particles3d::prepare(doc,&evaluated,image.time,cancelled)?;
        let (output,mut report)=crate::gpu_particles::draw_3d(&frame,draw,depth,cancelled)?;
        *image=output.readback_image()?;
        report.readback_bytes=image.width as u64*image.height as u64*16;
        report.upload_bytes+=report.readback_bytes;
        return Ok(report);
    }
    let positions = if let Some(atlas) = particle_sprite_atlas {
        atlas.particle_positions.clone()
    } else if let Some(positions) = resolved_positions {
        positions.to_vec()
    } else if version == 0 {
        let count = evaluated.amount.round();
        let seed = crate::effects::parameter(&evaluated, "seed");
        let speed = crate::effects::parameter(&evaluated, "speed");
        if !count.is_finite()
            || !(0.0..=500.0).contains(&count)
            || !seed.is_finite()
            || !(0.0..=65_535.0).contains(&seed)
            || seed.fract() != 0.0
            || !speed.is_finite()
        {
            return Err(error(
                "PARTICLE_ERROR",
                &effect.kind,
                "legacy particle parameters are invalid",
            ));
        }
        let seed = seed as u64;
        (0..count as i64)
            .map(|index| {
                let cx = particle_hash(index, 0, seed) * image.width as f64;
                let cy = (particle_hash(index, 1, seed) * image.height as f64
                    + image.time.seconds() * speed)
                    .rem_euclid(image.height as f64);
                [cx, cy]
            })
            .collect()
    } else {
        crate::effects::particle_samples_for_sprite(effect, image.width, image.height, image.time)
            .map_err(|failure| error("PARTICLE_ERROR", &effect.kind, &failure.to_string()))?
            .into_iter()
            .map(|sample| sample.position)
            .collect()
    };
    if appearance_samples.is_some_and(|samples| samples.len() != positions.len())
        || over_life_samples.is_some_and(|samples| samples.len() != positions.len())
    {
        return Err(error(
            "PARTICLE_ERROR",
            &effect.kind,
            "particle appearance samples do not match the resolved positions",
        ));
    }
    let baked_scale = evaluated
        .simulation_bake
        .as_ref()
        .filter(|reference| reference.frozen)
        .map_or(1.0, |reference| image.width as f64 / reference.width as f64);
    let radius = crate::effects::parameter(
        &evaluated,
        if version == 0 { "size" } else { "sprite_size" },
    ) * baked_scale;
    if !radius.is_finite()
        || if version == 0 {
            !(1.0..=30.0).contains(&radius)
        } else {
            !(0.25..=100.0).contains(&radius)
        }
    {
        return Err(error(
            "PARTICLE_ERROR",
            &effect.kind,
            "particle size is out of bounds",
        ));
    }
    let base_sprite = particle_sprite_atlas
        .and_then(|atlas| atlas.frames.first())
        .or(particle_sprite);
    let (radius_x, radius_y) = base_sprite.map_or((radius, radius), |sprite| {
        let longest = sprite.width.max(sprite.height).max(1) as f64;
        (
            radius * sprite.width as f64 / longest,
            radius * sprite.height as f64 / longest,
        )
    });
    let gpu_atlas = if let Some(atlas) = particle_sprite_atlas {
        let first = atlas.frames.first();
        if let Some(first) = first {
            Some(ParticleSpriteAtlas {
                width: first.width,
                height: first.height,
                frames: atlas
                    .frames
                    .iter()
                    .map(|frame| frame.pixels.clone())
                    .collect(),
            })
        } else if positions.is_empty() && atlas.particle_frame_indices.is_empty() {
            None
        } else {
            return Err(error(
                "PARTICLE_ERROR",
                &effect.kind,
                "particle sprite atlas is empty",
            ));
        }
    } else {
        particle_sprite.map(|sprite| ParticleSpriteAtlas {
            width: sprite.width,
            height: sprite.height,
            frames: vec![sprite.pixels.clone()],
        })
    };
    let frame_indices = particle_sprite_atlas.map(|atlas| atlas.particle_frame_indices.as_slice());
    if frame_indices.is_some_and(|indices| indices.len() != positions.len()) {
        return Err(error(
            "PARTICLE_ERROR",
            &effect.kind,
            "particle frame indices do not match the resolved positions",
        ));
    }
    let instances = positions
        .iter()
        .enumerate()
        .map(|(index, position)| {
            let (size_multiplier, rotation_degrees, color_multiplier, opacity) =
                if let Some(samples) = over_life_samples {
                    let sample = samples[index];
                    (
                        sample.size_multiplier,
                        sample.rotation_degrees,
                        sample.color_multiplier,
                        sample.opacity,
                    )
                } else if let Some(samples) = appearance_samples {
                    let sample = samples[index];
                    (
                        sample.size_multiplier,
                        sample.rotation_degrees,
                        sample.color_multiplier,
                        1.0,
                    )
                } else {
                    (1.0, 0.0, [1.0; 3], 1.0)
                };
            let sprite_layer = frame_indices.map_or(0, |indices| indices[index]);
            let half_size = [radius_x * size_multiplier, radius_y * size_multiplier];
            let legacy_base_radius_uv = size_multiplier == 1.0 && rotation_degrees == 0.0;
            let pixel_center_clip = if version != 0 && gpu_atlas.is_some() {
                crate::gpu_particles::cpu_sprite_pixel_center_clip(
                    *position,
                    half_size,
                    rotation_degrees,
                    legacy_base_radius_uv,
                    [image.width, image.height],
                )
            } else {
                None
            };
            ParticleDrawInstance {
                center: [position[0] as f32, position[1] as f32],
                half_size: [half_size[0] as f32, half_size[1] as f32],
                rotation_radians: rotation_degrees.to_radians() as f32,
                opacity: opacity as f32,
                color_multiplier: color_multiplier.map(|value| value as f32),
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                sprite_layer,
                uses_sprite: gpu_atlas.is_some(),
                pixel_center_clip_legacy_uv: legacy_base_radius_uv,
                pixel_center_clip,
            }
        })
        .collect::<Vec<_>>();
    if instances.iter().any(|instance| {
        instance
            .center
            .iter()
            .chain(instance.half_size.iter())
            .chain(instance.color_multiplier.iter())
            .chain([&instance.rotation_radians, &instance.opacity])
            .any(|value| !value.is_finite())
    }) {
        return Err(error(
            "PARTICLE_ERROR",
            &effect.kind,
            "particle samples contain non-finite GPU values",
        ));
    }
    validate_particle_clip_shader_capability(
        &effect.kind,
        supports_pixel_center_clip_v1,
        &instances,
    )?;
    let source_alpha_mask = version == 0;
    let context = crate::gpu_context::shared()
        .map_err(|failure| error("GPU_PARTICLE_UNAVAILABLE", &effect.kind, &failure))?;
    let (rendered, report) = crate::gpu_particles::draw(
        &context,
        shader,
        image,
        &instances,
        gpu_atlas.as_ref(),
        source_alpha_mask,
        crate::precision::depth(doc) as u8,
        cancelled,
    )?;
    check_cancelled(cancelled)?;
    *image = rendered;
    Ok(report)
}

/// Apply an inline graph particle effect to a resident frame. Particle state
/// and appearance are scalar simulation data; rasterization stays on the
/// resident GPU texture path and never reads the input pixels back.
pub(crate) struct GpuParticleEffectFrameOptions<'a> {
    pub shader: &'a str,
    pub supports_pixel_center_clip_v1: bool,
    pub resolved_samples: Option<&'a [crate::particle_core::ParticleSample]>,
    pub sprite_atlas: Option<&'a crate::gpu_particles::ParticleSpriteTextureArray>,
    pub sprite_frame_indices: Option<&'a [u32]>,
    pub sprite_size: Option<[u32; 2]>,
    pub cancelled: &'a dyn Fn() -> bool,
}

pub(crate) fn render_gpu_particle_effect_frame(
    doc: &Document,
    effect: &crate::document::Effect,
    frame: &crate::gpu_frame::GpuFrame,
    options: GpuParticleEffectFrameOptions<'_>,
) -> Result<crate::gpu_frame::GpuFrame> {
    use crate::gpu_particles::ParticleDrawInstance;

    let GpuParticleEffectFrameOptions {
        shader,
        supports_pixel_center_clip_v1,
        resolved_samples,
        sprite_atlas,
        sprite_frame_indices,
        sprite_size,
        cancelled,
    } = options;
    check_cancelled(cancelled)?;
    let width = frame.width();
    let height = frame.height();
    let time = frame.time();
    let evaluated = crate::effects::animated(effect, time);
    let version = crate::effects::particle_system_version(effect);
    if effect.kind=="density3d" {return crate::volume::render(doc,&evaluated,frame,cancelled);}
    if effect.kind=="particles3d" {
        let draw=crate::particles3d::prepare(doc,&evaluated,time,cancelled)?;
        return Ok(crate::gpu_particles::draw_3d(frame,draw,crate::precision::depth(doc) as u8,cancelled)?.0);
    }
    let samples = if let Some(samples) = resolved_samples {
        samples.to_vec()
    } else if version == 0 {
        Vec::new()
    } else {
        crate::effects::particle_samples_for_sprite(effect, width, height, time)
            .map_err(|failure| error("PARTICLE_ERROR", &effect.kind, &failure.to_string()))?
    };
    let positions = if let Some(samples) = resolved_samples {
        samples
            .iter()
            .map(|sample| sample.position)
            .collect::<Vec<_>>()
    } else if version == 0 {
        let count = evaluated.amount.round();
        let seed = crate::effects::parameter(&evaluated, "seed");
        let speed = crate::effects::parameter(&evaluated, "speed");
        if !count.is_finite()
            || !(0.0..=500.0).contains(&count)
            || !seed.is_finite()
            || !(0.0..=65_535.0).contains(&seed)
            || seed.fract() != 0.0
            || !speed.is_finite()
        {
            return Err(error(
                "PARTICLE_ERROR",
                &effect.kind,
                "legacy particle parameters are invalid",
            ));
        }
        (0..count as i64)
            .map(|index| {
                [
                    particle_hash(index, 0, seed as u64) * width as f64,
                    (particle_hash(index, 1, seed as u64) * height as f64 + time.seconds() * speed)
                        .rem_euclid(height as f64),
                ]
            })
            .collect::<Vec<_>>()
    } else {
        samples
            .iter()
            .map(|sample| sample.position)
            .collect::<Vec<_>>()
    };
    let baked_scale = evaluated
        .simulation_bake
        .as_ref()
        .filter(|reference| reference.frozen)
        .map_or(1.0, |reference| width as f64 / reference.width as f64);
    let radius = crate::effects::parameter(
        &evaluated,
        if version == 0 { "size" } else { "sprite_size" },
    ) * baked_scale;
    if !radius.is_finite()
        || if version == 0 {
            !(1.0..=30.0).contains(&radius)
        } else {
            !(0.25..=100.0).contains(&radius)
        }
    {
        return Err(error(
            "PARTICLE_ERROR",
            &effect.kind,
            "particle size is out of bounds",
        ));
    }
    let appearance = effect
        .particle_over_life
        .is_none()
        .then_some(effect.particle_appearance)
        .flatten();
    if (appearance.is_some() || effect.particle_over_life.is_some())
        && samples.len() != positions.len()
    {
        return Err(error(
            "PARTICLE_ERROR",
            &effect.kind,
            "particle appearance samples do not match resolved positions",
        ));
    }
    if sprite_frame_indices.is_some_and(|indices| indices.len() != positions.len()) {
        return Err(error(
            "PARTICLE_ERROR",
            &effect.kind,
            "sprite frame indices do not match resolved particles",
        ));
    }
    if sprite_atlas.is_some() != sprite_frame_indices.is_some()
        || sprite_atlas.is_some() != sprite_size.is_some()
    {
        return Err(error(
            "PARTICLE_ERROR",
            &effect.kind,
            "resident sprite atlas metadata is incomplete",
        ));
    }
    let instances = positions
        .iter()
        .enumerate()
        .map(|(index, position)| {
            let (size_multiplier, rotation_degrees, color_multiplier, opacity) =
                if let Some(curves) = &effect.particle_over_life {
                    let base = appearance.map_or(
                        crate::document::ParticleAppearanceSample {
                            size_multiplier: 1.0,
                            rotation_degrees: 0.0,
                            color_multiplier: [1.0; 3],
                        },
                        |config| config.sample(samples[index].id),
                    );
                    let value = curves
                        .resolve(base, samples[index].normalized_age)
                        .quantized_for_worker();
                    (
                        value.size_multiplier,
                        value.rotation_degrees,
                        value.color_multiplier,
                        value.opacity,
                    )
                } else if let Some(config) = appearance {
                    let value = config.sample(samples[index].id).quantized_for_worker();
                    (
                        value.size_multiplier,
                        value.rotation_degrees,
                        value.color_multiplier,
                        1.0,
                    )
                } else {
                    (1.0, 0.0, [1.0; 3], 1.0)
                };
            let half_size = sprite_size.map_or(
                [radius * size_multiplier; 2],
                |[sprite_width, sprite_height]| {
                    let longest = sprite_width.max(sprite_height).max(1) as f64;
                    [
                        radius * sprite_width as f64 / longest * size_multiplier,
                        radius * sprite_height as f64 / longest * size_multiplier,
                    ]
                },
            );
            let pixel_center_clip = if version != 0 && sprite_atlas.is_some() {
                crate::gpu_particles::cpu_sprite_pixel_center_clip(
                    *position,
                    half_size,
                    rotation_degrees,
                    size_multiplier == 1.0 && rotation_degrees == 0.0,
                    [frame.width(), frame.height()],
                )
            } else {
                None
            };
            ParticleDrawInstance {
                center: [position[0] as f32, position[1] as f32],
                half_size: half_size.map(|value| value as f32),
                rotation_radians: rotation_degrees.to_radians() as f32,
                opacity: opacity as f32,
                color_multiplier: color_multiplier.map(|value| value as f32),
                uv_rect: [0.0, 0.0, 1.0, 1.0],
                sprite_layer: sprite_frame_indices.map_or(0, |indices| indices[index]),
                uses_sprite: sprite_atlas.is_some(),
                pixel_center_clip_legacy_uv: size_multiplier == 1.0 && rotation_degrees == 0.0,
                pixel_center_clip,
            }
        })
        .collect::<Vec<_>>();
    validate_particle_clip_shader_capability(
        &effect.kind,
        supports_pixel_center_clip_v1,
        &instances,
    )?;
    let (output, _) = crate::gpu_particles::draw_frame(
        frame,
        shader,
        &instances,
        sprite_atlas,
        version == 0,
        crate::precision::depth(doc) as u8,
        cancelled,
    )?;
    check_cancelled(cancelled)?;
    Ok(output)
}

fn particle_hash(x: i64, y: i64, seed: u64) -> f64 {
    let mut value = (x as u64).wrapping_mul(0x9e3779b97f4a7c15)
        ^ (y as u64).wrapping_mul(0xbf58476d1ce4e5b9)
        ^ seed;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((value ^ (value >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod gpu_particle_routing_tests {
    use super::*;

    struct ParticleRegistryFixture {
        root: std::path::PathBuf,
        _runtime_guard: std::sync::MutexGuard<'static, ()>,
    }

    impl ParticleRegistryFixture {
        fn enabled() -> Self {
            Self::configured(false, false)
        }

        fn enabled_with_invert_and_wave() -> Self {
            Self::configured(true, true)
        }

        fn set_clip_capability(&self, enabled: bool) {
            let manifest_path = self
                .root
                .join("packages/external-builtin-particles")
                .join(crate::plugin_api::MANIFEST_FILE);
            let mut manifest: serde_json::Value = serde_json::from_slice(
                &std::fs::read(&manifest_path).expect("read test particle manifest"),
            )
            .expect("parse test particle manifest");
            let capabilities = manifest
                .get_mut("capabilities")
                .and_then(serde_json::Value::as_array_mut)
                .expect("particle manifest capabilities array");
            capabilities.retain(|capability| {
                capability.as_str()
                    != Some(crate::plugin_api::GPU_PARTICLE_PIXEL_CENTER_CLIP_CAPABILITY)
            });
            if enabled {
                capabilities.push(serde_json::Value::String(
                    crate::plugin_api::GPU_PARTICLE_PIXEL_CENTER_CLIP_CAPABILITY.into(),
                ));
            }
            std::fs::write(
                &manifest_path,
                serde_json::to_vec_pretty(&manifest).expect("serialize test particle manifest"),
            )
            .expect("write test particle manifest");
            crate::plugin_api::configure_external_effects(
                self.root.join("packages"),
                std::collections::BTreeSet::from(["com.aetherflow.builtin.particles".to_owned()]),
            )
            .expect("reload test particle registry");
        }

        fn configured(include_invert: bool, include_wave: bool) -> Self {
            let runtime_guard = crate::plugin_api::external_runtime_test_guard();
            let root = std::env::temp_dir().join(format!(
                "afs-particle-routing-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let packages = root.join("packages");
            let particle_package = packages.join("external-builtin-particles");
            let empty = root.join("empty");
            std::fs::create_dir_all(&particle_package).unwrap();
            std::fs::create_dir_all(&empty).unwrap();
            let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
            let particle_source = source.join("examples/plugins/external-builtin-particles");
            for name in [crate::plugin_api::MANIFEST_FILE, "particles.wgsl"] {
                std::fs::copy(particle_source.join(name), particle_package.join(name)).unwrap();
            }
            let mut enabled =
                std::collections::BTreeSet::from(["com.aetherflow.builtin.particles".to_owned()]);
            if include_invert {
                let invert_package = packages.join("external-invert");
                std::fs::create_dir_all(&invert_package).unwrap();
                let invert_source = source.join("examples/plugins/external-invert");
                for name in [crate::plugin_api::MANIFEST_FILE, "external_invert.wgsl"] {
                    std::fs::copy(invert_source.join(name), invert_package.join(name)).unwrap();
                }
                enabled.insert(crate::plugin_api::BUILTIN_INVERT_ID.to_owned());
            }
            if include_wave {
                let wave_package = packages.join("external-builtin-wave");
                std::fs::create_dir_all(&wave_package).unwrap();
                let wave_source = source.join("examples/plugins/external-builtin-wave");
                for name in [crate::plugin_api::MANIFEST_FILE, "wave.wgsl"] {
                    std::fs::copy(wave_source.join(name), wave_package.join(name)).unwrap();
                }
                enabled.insert("com.aetherflow.builtin.wave-distort".to_owned());
            }
            crate::plugin_api::configure_external_effects(packages, enabled).unwrap();
            Self {
                root,
                _runtime_guard: runtime_guard,
            }
        }
    }

    impl Drop for ParticleRegistryFixture {
        fn drop(&mut self) {
            let _ = crate::plugin_api::configure_external_effects(
                self.root.join("empty"),
                std::collections::BTreeSet::new(),
            );
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn pixel_center_clipping_requires_the_advertised_particle_shader_capability() {
        let clipped_sprite = crate::gpu_particles::ParticleDrawInstance {
            center: [4.0, 4.0],
            half_size: [1.0, 1.0],
            rotation_radians: 0.0,
            opacity: 1.0,
            color_multiplier: [1.0; 3],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            sprite_layer: 0,
            uses_sprite: true,
            pixel_center_clip_legacy_uv: false,
            pixel_center_clip: Some([2, 5, 2, 5]),
        };
        let refusal = validate_particle_clip_shader_capability(
            "com.aetherflow.builtin.particles",
            false,
            std::slice::from_ref(&clipped_sprite),
        )
        .expect_err("an old shader must not receive the extended instance flags");
        assert!(refusal
            .to_string()
            .contains("particle-pixel-center-clip.v1 shader capability"));
        assert!(validate_particle_clip_shader_capability(
            "com.aetherflow.builtin.particles",
            true,
            std::slice::from_ref(&clipped_sprite),
        )
        .is_ok());

        // Legacy point/circle draws do not set clip bounds and remain valid
        // with older particle shaders that advertise only the original ABI.
        let legacy_circle = crate::gpu_particles::ParticleDrawInstance {
            uses_sprite: false,
            pixel_center_clip: None,
            ..clipped_sprite
        };
        assert!(validate_particle_clip_shader_capability(
            "particles",
            false,
            std::slice::from_ref(&legacy_circle),
        )
        .is_ok());
    }

    #[test]
    fn shipped_legacy_particle_alias_resolves_to_gpu_renderer() {
        let _fixture = ParticleRegistryFixture::enabled();
        assert!(is_gpu_particle_effect("particles"));
        assert!(is_gpu_particle_effect("com.aetherflow.builtin.particles"));
        assert!(!is_gpu_particle_effect("wave"));
    }

    // CPU reference for the production matte contract: mask the consumer layer's
    // premultiplied contribution, then source-over that contribution onto the
    // independently rendered canvas. `editor::blank()` retains a visible opaque
    // background, which must not be multiplied by the consumer's matte.
    fn cpu_matted_layer_over_background(
        doc: &crate::document::Document,
        consumer_id: &str,
        source_id: &str,
        matte: &Image,
        time: Time,
        mode: &str,
    ) -> crate::Result<Image> {
        // Both renders below must use the independent CPU scene reference. The
        // guard is scoped to this helper and drops before the caller dispatches GPU work.
        let cpu_scene_reference = crate::scene3d::force_cpu_scene_reference();
        let mut consumer_doc = doc.clone();
        for layer in &mut consumer_doc.composition_mut().layers {
            if layer.id == consumer_id {
                layer.visible = true;
                layer.matte = None;
            } else {
                if layer.id == source_id {
                    layer.effects.clear();
                }
                if layer.camera.is_none() && layer.light.is_none() {
                    layer.visible = false;
                }
            }
        }
        let consumer_scene_3d = consumer_doc
            .composition()
            .layers
            .iter()
            .any(|layer| layer.id == consumer_id && layer.scene_3d);
        let overrides_before_consumer = crate::scene3d::cpu_scene_reference_override_calls();
        let mut consumer = at_time(&consumer_doc, time)?;
        if consumer_scene_3d {
            assert!(
                crate::scene3d::cpu_scene_reference_override_calls() > overrides_before_consumer,
                "3D consumer CPU oracle must exercise the forced CPU scene rasterizer"
            );
        }
        // Start from the original document so unrelated visible background layers
        // retain their authored order and visibility. Only the consumer and its matte
        // source are hidden in this independently rendered base.
        let mut background_doc = doc.clone();
        for layer in &mut background_doc.composition_mut().layers {
            if layer.id == consumer_id {
                layer.visible = false;
                layer.matte = None;
                layer.effects.clear();
            } else if layer.id == source_id {
                layer.visible = false;
                layer.effects.clear();
            }
        }
        let mut expected = at_time(&background_doc, time)?;
        if consumer.pixels.len() != matte.pixels.len()
            || expected.pixels.len() != consumer.pixels.len()
        {
            return Err(error(
                "INVALID_LAYER_CONTRIBUTION",
                consumer_id,
                "matte fixture extents differ",
            ));
        }
        let background_witness = expected
            .pixels
            .iter()
            .position(|background_pixel| background_pixel[3] == 1.0)
            .expect("fixture retains an opaque editor background pixel");
        let original_background = expected.pixels[background_witness];
        for (actual, expected_background) in original_background
            .iter()
            .zip([0.015_f32, 0.025, 0.065, 1.0])
        {
            assert!(
                (actual - expected_background).abs() <= 1.0e-6,
                "uncovered consumer pixel must retain the editor background: {actual} vs {expected_background}"
            );
        }
        for ((dst, source_pixel), matte_pixel) in expected
            .pixels
            .iter_mut()
            .zip(consumer.pixels.iter_mut())
            .zip(&matte.pixels)
        {
            let mut coverage = if mode.starts_with("luma") {
                matte_pixel[0] * 0.2126 + matte_pixel[1] * 0.7152 + matte_pixel[2] * 0.0722
            } else {
                matte_pixel[3]
            };
            if mode.ends_with("inverted") {
                coverage = 1.0 - coverage;
            }
            let coverage = coverage.clamp(0.0, 1.0);
            for component in source_pixel.iter_mut() {
                *component *= coverage;
            }
            let zero_contribution = source_pixel.iter().all(|component| *component == 0.0);
            let background_before = *dst;
            blend_pixel(dst, *source_pixel, "normal");
            crate::precision::pixel(doc, dst);
            if zero_contribution {
                assert_eq!(
                    *dst, background_before,
                    "zero masked consumer contribution must preserve its background pixel"
                );
            }
        }
        // Some inverted matte modes may have no zero-contribution pixels; when present, each
        // is checked above without making their existence a fixture precondition.
        drop(cpu_scene_reference);
        Ok(expected)
    }

    #[test]
    #[ignore = "requires a native GPU; compares resident 3D matte particle output with the independent CPU reference"]
    fn native_3d_matte_source_runs_legacy_particles_on_resident_gpu() {
        let _fixture = ParticleRegistryFixture::enabled_with_invert_and_wave();
        let mut doc = crate::editor::blank();
        crate::editor::feature(&mut doc, "scene-3d.v1");
        crate::editor::feature(&mut doc, "object-transform-3d.v1");
        crate::editor::feature(&mut doc, "blend-mattes.v1");
        crate::editor::feature(&mut doc, "color-effects.v1");
        crate::editor::feature(&mut doc, "image-effects.v1");
        doc.composition_mut().width = 48;
        doc.composition_mut().height = 36;
        let (doc, consumer_id) = crate::primitives::add(&doc, "cube").unwrap();
        let (mut doc, source_id) = crate::primitives::add(&doc, "cube").unwrap();
        doc = crate::scene3d::add_camera(&doc).unwrap().0;
        let consumer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == consumer_id)
            .unwrap();
        consumer.object_transform.as_mut().unwrap().position = [22.0, 18.0, 0.0];
        consumer.object_transform.as_mut().unwrap().rotation = [4.0, -7.0, 11.0];
        consumer.matte = Some(crate::document::TrackMatte {
            layer: source_id.clone(),
            mode: "alpha".into(),
        });
        let source = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == source_id)
            .unwrap();
        source.visible = false;
        source.object_transform.as_mut().unwrap().position = [24.0, 18.0, 0.0];
        source.object_transform.as_mut().unwrap().rotation = [-3.0, 6.0, -9.0];
        let mut particle = crate::effects::default_effect("particles");
        particle.amount = 9.0;
        particle.params.extend(
            [
                ("particle_system_version", 0.0),
                ("size", 2.5),
                ("speed", 2.0),
                ("seed", 37.0),
            ]
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value)),
        );
        let mut prefix = crate::effects::default_effect("invert");
        prefix.amount = 0.2;
        prefix.animation.insert(
            "amount".into(),
            crate::document::Track {
                property: "amount".into(),
                interpolation: "linear".into(),
                keys: vec![
                    crate::document::Key {
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!(0.1),
                        tangents: None,
                    },
                    crate::document::Key {
                        time: Time::new(1, 1).unwrap(),
                        value: serde_json::json!(0.9),
                        tangents: None,
                    },
                ],
            },
        );
        let mut wave_before = crate::effects::default_effect("wave");
        wave_before.amount = 3.0;
        wave_before.params.insert("scale".into(), 11.0);
        wave_before.params.insert("speed".into(), 3.0);
        let mut wave_after = crate::effects::default_effect("wave");
        wave_after.amount = 2.0;
        wave_after.params.insert("scale".into(), 17.0);
        wave_after.params.insert("speed".into(), 2.0);
        let mut suffix = crate::effects::default_effect("invert");
        suffix.amount = 0.35;
        doc.composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == source_id)
            .unwrap()
            .effects
            .extend([
                prefix.clone(),
                wave_before.clone(),
                particle.clone(),
                wave_after.clone(),
                suffix.clone(),
            ]);
        crate::precision::set(&mut doc, 32).unwrap();
        doc.validate().unwrap();

        reset_cpu_pixel_path_counters();
        crate::gpu_particles::clear_reports();
        let times = [
            (Time::new(0, 1).unwrap(), None),
            (Time::new(1, 2).unwrap(), None),
            (Time::new(1, 2).unwrap(), Some(Time::new(0, 1).unwrap())),
        ];
        let mut actuals = Vec::with_capacity(times.len());
        for (time, render_time) in times {
            let mut render_doc = doc.clone();
            render_doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == source_id)
                .unwrap()
                .render_time = render_time;
            let actual = at_time_gpu_cancelable(&render_doc, time, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
            assert_eq!(
                cpu_pixel_path_counters(),
                CpuPixelPathCounters::default(),
                "the production composition must not use a CPU pixel fallback"
            );
            actuals.push((time, render_time, actual));
        }
        let reports = crate::gpu_particles::take_reports();
        assert!(
            !reports.is_empty(),
            "matte source should dispatch GPU particles"
        );
        assert!(reports.iter().all(|report| report.readback_bytes == 0));
        // The installed plugin implements this effect as a GPU package, not a
        // CPU worker. Disable that package only after GPU frames are captured
        // so the reference below selects the host-owned CPU legacy oracle.
        crate::plugin_api::configure_external_effects(
            _fixture.root.join("empty"),
            std::collections::BTreeSet::new(),
        )
        .unwrap();

        let mut time_outputs = Vec::new();
        for (time, render_time, actual) in actuals {
            // Render the hidden matte layer's 3D source with its camera, then
            // apply the authored prefix, legacy source-alpha particle effect,
            // and suffix in order. This is the CPU matte-source contract and
            // does not call the GPU particle route.
            let mut source_doc = doc.clone();
            source_doc
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == source_id)
                .unwrap()
                .render_time = render_time;
            for layer in &mut source_doc.composition_mut().layers {
                layer.matte = None;
                layer.blend = "normal".into();
                if layer.id == source_id {
                    layer.visible = true;
                    layer.effects.clear();
                } else if layer.camera.is_none() && layer.light.is_none() {
                    layer.visible = false;
                    layer.effects.clear();
                }
            }
            let overrides_before_source = crate::scene3d::cpu_scene_reference_override_calls();
            let cpu_scene_reference = crate::scene3d::force_cpu_scene_reference();
            let mut matte = at_time(&source_doc, time).unwrap();
            assert!(
                crate::scene3d::cpu_scene_reference_override_calls() > overrides_before_source,
                "legacy particle CPU source oracle must use the forced CPU scene rasterizer"
            );
            drop(cpu_scene_reference);
            matte.time = render_time.unwrap_or(time);
            for effect in [&prefix, &wave_before, &particle, &wave_after, &suffix] {
                crate::effects::try_apply_precision(
                    &mut matte,
                    std::slice::from_ref(effect),
                    crate::precision::hdr(&doc),
                )
                .expect("CPU effect reference should accept the fixed test effect");
            }

            // Build the CPU oracle as an isolated matted consumer contribution over the
            // separately rendered background, matching the production canvas order.
            let expected = cpu_matted_layer_over_background(
                &doc,
                &consumer_id,
                &source_id,
                &matte,
                time,
                "alpha",
            )
            .expect("CPU reference masks only the consumer before compositing");

            assert_eq!((actual.width, actual.height, actual.time), (48, 36, time));
            assert_eq!((expected.width, expected.height), (48, 36));
            assert!(expected.pixels.iter().any(|pixel| pixel[3] > 0.0));
            for (index, (gpu, cpu)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
                for channel in 0..4 {
                    assert!(
                        (gpu[channel] - cpu[channel]).abs() <= 3.0e-5,
                        "time {time:?}, pixel {index}, channel {channel}: GPU {} != independent CPU {}",
                        gpu[channel],
                        cpu[channel]
                    );
                }
            }
            time_outputs.push(actual.pixels);
        }
        assert_ne!(
            time_outputs[0], time_outputs[1],
            "particle frame time must affect the matte source"
        );
        assert_ne!(
            time_outputs[1], time_outputs[2],
            "ordinary animated effects on the matte source must use render_time overrides"
        );
    }

    #[test]
    fn legacy_particle_hash_matches_worker_centers() {
        assert!((particle_hash(0, 0, 7) - 0.0729703985808493).abs() < 1e-16);
        assert!((particle_hash(0, 1, 7) - 0.34773390928640746).abs() < 1e-16);
        assert!((particle_hash(1, 0, 7) - 0.96629362080933).abs() < 1e-16);
    }

    #[test]
    fn outlined_svg_source_read_rejects_oversized_files_before_loading() {
        let path =
            std::env::temp_dir().join(format!("aetherflow-oversized-svg-{}", std::process::id()));
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
            .unwrap();
        file.set_len(2 * 1024 * 1024 + 1).unwrap();
        drop(file);
        let result = read_bounded_outlined_svg(&path, "text-test");
        let _ = std::fs::remove_file(&path);
        let error = result.unwrap_err();
        assert_eq!(error.code, "LIMIT_EXCEEDED");
        assert!(error.message.contains("2 MiB"));
    }

    #[test]
    #[ignore = "requires a native GPU; covers particle 3D matte source emitters and refusal behavior"]
    fn native_3d_matte_particle_v2_emitters_cover_matte_modes_and_refuse_unavailable_packages() {
        use crate::document::{
            ParticleCurveDistribution, ParticleCurveEmitter, ParticleEmitterSampling,
            ParticleEmitterSource, ParticleSpriteSource, PathGeometryV1, PathStyleV1, ProjectItem,
            TrackMatte,
        };

        let fixture = ParticleRegistryFixture::enabled();
        let time = Time::new(1, 2).unwrap();
        let modes = ["alpha", "alpha-inverted", "luma", "luma-inverted"];
        let mut outputs_by_input = Vec::new();

        for input_kind in ["curve", "image"] {
            let mut doc = crate::editor::blank();
            crate::editor::feature(&mut doc, "scene-3d.v1");
            crate::editor::feature(&mut doc, "object-transform-3d.v1");
            crate::editor::feature(&mut doc, "blend-mattes.v1");
            crate::editor::feature(&mut doc, "color-effects.v1");
            crate::editor::feature(&mut doc, "image-effects.v1");
            crate::editor::feature(&mut doc, "particle-image-emitter.v1");
            crate::editor::feature(&mut doc, "project-items.v1");
            crate::editor::feature(&mut doc, "media-sources.v1");
            doc.composition_mut().width = 48;
            doc.composition_mut().height = 36;
            crate::precision::set(&mut doc, 32).unwrap();
            let (doc, consumer_id) = crate::primitives::add(&doc, "cube").unwrap();
            let (mut doc, source_id) = crate::primitives::add(&doc, "cube").unwrap();
            doc = crate::scene3d::add_camera(&doc).unwrap().0;
            {
                let composition = doc.composition_mut();
                let consumer = composition
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == consumer_id)
                    .unwrap();
                consumer.object_transform.as_mut().unwrap().position = [22.0, 18.0, 0.0];
                consumer.object_transform.as_mut().unwrap().rotation = [4.0, -7.0, 11.0];
                consumer.matte = Some(TrackMatte {
                    layer: source_id.clone(),
                    mode: "alpha".into(),
                });
                let source = composition
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == source_id)
                    .unwrap();
                source.visible = false;
                source.object_transform.as_mut().unwrap().position = [24.0, 18.0, 0.0];
                source.object_transform.as_mut().unwrap().rotation = [-3.0, 6.0, -9.0];
            }

            let mut particle = crate::effects::default_effect("particles");
            for (key, value) in [
                ("particle_system_version", 2.0),
                ("emission_mode", 1.0),
                (
                    "emitter_shape",
                    if input_kind == "curve" { 2.0 } else { 3.0 },
                ),
                ("burst_count", 6.0),
                ("burst_time", 0.0),
                ("lifetime", 2.0),
                ("velocity_x", 0.0),
                ("velocity_y", 0.0),
                ("seed", 37.0),
                ("size", 2.5),
            ] {
                particle.params.insert(key.into(), value);
            }
            if input_kind == "curve" {
                crate::editor::feature(&mut doc, "particle-curve-emitter.v1");
                crate::editor::feature(&mut doc, "particle-sprites.v1");
                crate::editor::feature(&mut doc, "path-strokes.v1");
                let sprite_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("examples/media/Gradient.png");
                doc.assets.push(ProjectItem {
                    path_geometry: None,
                    primitive: None,
                    shape: None,
                    path: Some(sprite_path.to_string_lossy().into_owned()),
                    duration: None,
                    id: "matte-particle-sprite".into(),
                    name: "Matte particle sprite".into(),
                    kind: "image".into(),
                    size: [48.0, 36.0],
                    color_linear: [1.0; 4],
                });
                doc.assets.push(ProjectItem {
                    path_geometry: Some(PathGeometryV1 {
                        version: 1,
                        geometry_modifiers: vec![],
                        closed: false,
                        points: vec![
                            [4.0, 18.0],
                            [4.0, 18.0],
                            [16.0, 18.0],
                            [44.0, 18.0],
                            [32.0, 18.0],
                            [44.0, 18.0],
                        ],
                    }),
                    primitive: None,
                    shape: None,
                    path: None,
                    duration: None,
                    id: "matte-particle-curve".into(),
                    name: "Matte particle curve".into(),
                    kind: "solid".into(),
                    size: [48.0, 36.0],
                    color_linear: [1.0; 4],
                });
                let mut path_layer = doc.composition().layers[0].clone();
                path_layer.id = "matte-particle-curve-layer".into();
                path_layer.name = "Matte particle curve".into();
                path_layer.source = Some("matte-particle-curve".into());
                path_layer.path_style = Some(PathStyleV1::new_path_default(false));
                path_layer.visible = false;
                path_layer.matte = None;
                path_layer.effects.clear();
                let composition = doc.composition_mut();
                composition.layer_order.push(path_layer.id.clone());
                composition.layers.push(path_layer);
                particle.curve_emitter = Some(ParticleCurveEmitter {
                    source_layer_id: "matte-particle-curve-layer".into(),
                    distribution: ParticleCurveDistribution::Even,
                    start_percent: 0.0,
                    end_percent: 100.0,
                    tangent_speed: 0.0,
                });
                particle.sprite_source = Some(ParticleSpriteSource::Image {
                    asset_id: "matte-particle-sprite".into(),
                });
            } else {
                crate::editor::feature(&mut doc, "particle-image-emitter.v1");
                let image_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("examples/media/Gradient.png");
                doc.assets.push(ProjectItem {
                    path_geometry: None,
                    primitive: None,
                    shape: None,
                    path: Some(image_path.to_string_lossy().into_owned()),
                    duration: None,
                    id: "matte-particle-emitter-image".into(),
                    name: "Matte particle emitter image".into(),
                    kind: "image".into(),
                    size: [48.0, 36.0],
                    color_linear: [1.0; 4],
                });
                let mut image_layer = doc.composition().layers[0].clone();
                image_layer.id = "matte-particle-image-layer".into();
                image_layer.name = "Matte particle image".into();
                image_layer.source = Some("matte-particle-emitter-image".into());
                image_layer.visible = false;
                image_layer.matte = None;
                image_layer.effects.clear();
                let composition = doc.composition_mut();
                composition.layer_order.push(image_layer.id.clone());
                composition.layers.push(image_layer);
                particle.emitter_source = Some(ParticleEmitterSource {
                    source_layer_id: "matte-particle-image-layer".into(),
                    sampling: ParticleEmitterSampling::AlphaWeighted,
                    precomp_frame: None,
                });
            }
            doc.composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == source_id)
                .unwrap()
                .effects = vec![particle.clone()];
            doc.validate().unwrap();

            // Match the GPU matte-source sequence: render the isolated 3D source,
            // then apply its particle effect as a resident GPU stage.
            let sprite_inputs = resolve_gpu_particle_sprite_inputs(
                &doc,
                &source_id,
                &particle,
                [48, 36],
                time,
                0,
                &|| false,
            )
            .expect("production GPU particle resolver should accept the fixture");
            let gpu_positions = sprite_inputs
                .samples
                .iter()
                .map(|sample| sample.position)
                .collect::<Vec<_>>();
            let gpu_sprite_dimensions = sprite_inputs
                .atlas
                .as_ref()
                .map(|atlas| [atlas.width, atlas.height, atlas.layers]);
            let gpu_frame_indices = sprite_inputs.frame_indices.clone();
            if input_kind == "curve" {
                assert_eq!(gpu_sprite_dimensions, Some([320, 160, 1]));
                assert_eq!(gpu_frame_indices, Some(vec![0; gpu_positions.len()]));
            } else {
                assert_eq!(gpu_sprite_dimensions, None);
                assert_eq!(gpu_frame_indices, None);
            }
            let source_layer = doc
                .composition()
                .layers
                .iter()
                .find(|layer| layer.id == source_id)
                .expect("particle matte source layer exists");
            if input_kind == "curve" {
                // Exercise manifest discovery and the real isolated matte-source
                // renderer with an otherwise-valid old particle package. The
                // renderer must refuse before dispatching particle work.
                fixture.set_clip_capability(false);
                reset_cpu_pixel_path_counters();
                crate::gpu_particles::clear_reports();
                let refusal = gpu_isolated_scene_matte_source(
                    &doc,
                    source_layer,
                    time,
                    0,
                    RenderTarget::full(doc.composition()),
                    true,
                    &|| false,
                )
                .err()
                .expect("old particle manifest must refuse clipped sprite instances");
                assert_eq!(refusal.code, "GPU_PARTICLE_PACKAGE");
                assert!(refusal
                    .message
                    .contains("particle-pixel-center-clip.v1 shader capability"));
                assert_eq!(cpu_pixel_path_counters(), CpuPixelPathCounters::default());
                assert!(crate::gpu_particles::take_reports().is_empty());
                fixture.set_clip_capability(true);
            }

            let gpu_matte_frame = gpu_isolated_scene_matte_source(
                &doc,
                source_layer,
                time,
                0,
                RenderTarget::full(doc.composition()),
                true,
                &|| false,
            )
            .expect("production isolated matte-source route should render")
            .expect("fixture should be admitted by the production isolated matte route");
            let gpu_matte = gpu_matte_frame
                .readback_image()
                .expect("isolated source readback is test-only");

            let mut mode_outputs = Vec::new();
            for mode in modes {
                doc.composition_mut()
                    .layers
                    .iter_mut()
                    .find(|layer| layer.id == consumer_id)
                    .unwrap()
                    .matte
                    .as_mut()
                    .unwrap()
                    .mode = mode.into();
                doc.validate().unwrap();
                reset_cpu_pixel_path_counters();
                crate::gpu_particles::clear_reports();
                let actual = at_time_gpu_cancelable(&doc, time, &|| false)
                    .unwrap()
                    .readback_image()
                    .unwrap();
                assert_eq!((actual.width, actual.height, actual.time), (48, 36, time));
                assert_eq!(
                    cpu_pixel_path_counters(),
                    CpuPixelPathCounters::default(),
                    "production 3D matte source render must stay off CPU pixels ({input_kind}/{mode})"
                );
                let reports = crate::gpu_particles::take_reports();
                assert!(
                    !reports.is_empty(),
                    "GPU particle dispatch missing ({input_kind}/{mode})"
                );
                assert!(reports.iter().all(|report| report.readback_bytes == 0));
                mode_outputs.push((mode, actual.pixels));
            }

            // Switch only the test oracle to the host legacy implementation after
            // capturing all resident-GPU outputs for this emitter input.
            crate::plugin_api::configure_external_effects(
                fixture.root.join("empty"),
                std::collections::BTreeSet::new(),
            )
            .unwrap();

            // The reference renders the scene source with its camera and no GPU effect,
            // then supplies independently resolved scalar emitter positions to the
            // existing CPU particle rasterizer. All composition/matte pixels are CPU oracle only.
            let mut source_doc = doc.clone();
            for layer in &mut source_doc.composition_mut().layers {
                layer.matte = None;
                layer.blend = "normal".into();
                if layer.id == source_id {
                    layer.visible = true;
                    layer.effects.clear();
                } else if layer.camera.is_none() && layer.light.is_none() {
                    layer.visible = false;
                    layer.effects.clear();
                }
            }
            crate::scene3d::reset_cpu_scene_reference_override_calls();
            let cpu_scene_reference = crate::scene3d::force_cpu_scene_reference();
            let mut matte = at_time(&source_doc, time).unwrap();
            assert!(
                crate::scene3d::cpu_scene_reference_override_calls() > 0,
                "matte CPU oracle must exercise the forced CPU scene rasterizer"
            );
            drop(cpu_scene_reference);
            let states = if input_kind == "curve" {
                crate::particle_curve::states_at(&doc, &source_id, &particle, 48, 36, time).unwrap()
            } else {
                crate::particle_emitter::states_at(&doc, &source_id, &particle, 48, 36, time)
                    .unwrap()
            };
            let positions = states
                .iter()
                .map(|state| state.sample_at(time).unwrap().unwrap().position)
                .collect::<Vec<_>>();
            assert_eq!(gpu_positions, positions, "GPU and CPU resolved samples");
            assert_eq!((gpu_matte.width, gpu_matte.height), (48, 36));
            let (sprite_atlas, cpu_sprite_dimensions) = if input_kind == "curve" {
                let item = doc
                    .assets
                    .iter()
                    .find(|asset| asset.id == "matte-particle-sprite")
                    .expect("the curve fixture has an image sprite asset");
                let raster = crate::media::raster_object(item, time, None)
                    .expect("CPU oracle should decode the declared sprite asset");
                let pixels = crate::mesh_texture::linear_pixels(&raster);
                assert_eq!(pixels.len(), (raster.width * raster.height) as usize);
                (
                    Some(crate::plugin_api::WorkerSpriteAtlas {
                        frames: vec![crate::plugin_api::WorkerSprite {
                            width: raster.width,
                            height: raster.height,
                            pixels,
                        }],
                        particle_positions: positions.clone(),
                        particle_frame_indices: vec![0; positions.len()],
                    }),
                    Some([raster.width, raster.height]),
                )
            } else {
                (None, None)
            };
            if input_kind == "curve" {
                assert_eq!(
                    gpu_sprite_dimensions,
                    cpu_sprite_dimensions.map(|dims| [dims[0], dims[1], 1])
                );
            }
            let mut sprite_upload_max_delta = 0.0_f32;
            let mut first_sprite_upload_difference = None;
            if let Some(cpu_atlas) = sprite_atlas.as_ref() {
                let item = doc
                    .assets
                    .iter()
                    .find(|asset| asset.id == "matte-particle-sprite")
                    .expect("curve fixture sprite asset exists");
                let path = std::path::Path::new(item.path.as_deref().unwrap());
                let (decoded, key) =
                    crate::media::decode_gpu_source_with_key_cancelable(path, &|| false)
                        .expect("GPU sprite decoder should accept the image");
                let gpu_uploaded = crate::gpu_media::upload_static_decoded_cached(
                    &key,
                    &decoded,
                    decoded.width,
                    decoded.height,
                    time,
                    crate::precision::depth(&doc) as u8,
                    crate::precision::hdr(&doc),
                )
                .expect("GPU sprite upload should match the production cached upload");
                let uploaded_image = gpu_uploaded
                    .readback_image()
                    .expect("GPU sprite input readback is test-only");
                let cpu_pixels = &cpu_atlas.frames[0].pixels;
                assert_eq!(uploaded_image.pixels.len(), cpu_pixels.len());
                for (index, (gpu, cpu)) in uploaded_image.pixels.iter().zip(cpu_pixels).enumerate()
                {
                    for channel in 0..4 {
                        assert!(
                            gpu[channel].is_finite(),
                            "non-finite uploaded sprite at {index}/{channel}"
                        );
                        assert!(
                            cpu[channel].is_finite(),
                            "non-finite CPU sprite at {index}/{channel}"
                        );
                        let delta = (gpu[channel] - cpu[channel]).abs();
                        if delta > sprite_upload_max_delta {
                            sprite_upload_max_delta = delta;
                            first_sprite_upload_difference =
                                Some((index, channel, gpu[channel], cpu[channel]));
                        }
                    }
                }
            }
            crate::effects::try_apply_precision_with_resolved_particle_payload(
                &mut matte,
                std::slice::from_ref(&particle),
                crate::precision::hdr(&doc),
                None,
                sprite_atlas.as_ref(),
                Some(&positions),
                None,
            )
            .expect("CPU particle raster reference should accept resolved v2 emitter positions");

            let mut pre_matte_max_delta = 0.0_f32;
            let mut first_pre_matte_difference = None;
            for (index, (gpu, cpu)) in gpu_matte.pixels.iter().zip(&matte.pixels).enumerate() {
                for channel in 0..4 {
                    assert!(
                        gpu[channel].is_finite(),
                        "non-finite GPU matte at {index}/{channel}"
                    );
                    assert!(
                        cpu[channel].is_finite(),
                        "non-finite CPU matte at {index}/{channel}"
                    );
                    let delta = (gpu[channel] - cpu[channel]).abs();
                    if delta > pre_matte_max_delta {
                        pre_matte_max_delta = delta;
                        first_pre_matte_difference =
                            Some((index, channel, gpu[channel], cpu[channel]));
                    }
                }
            }
            eprintln!(
                "particle isolated-matte input={input_kind} gpu_sprite={gpu_sprite_dimensions:?} cpu_sprite={cpu_sprite_dimensions:?} frames={gpu_frame_indices:?} positions={gpu_positions:?} sprite_size={} legacy_size_param={:?} sprite_upload_max_delta={sprite_upload_max_delta} first_sprite_upload_difference={first_sprite_upload_difference:?} pixel779_gpu={:?} pixel779_cpu={:?} particle_max_delta={pre_matte_max_delta} first_particle_difference={first_pre_matte_difference:?}",
                crate::effects::parameter(&particle, "sprite_size"),
                particle.params.get("size"),
                gpu_matte.pixels[779],
                matte.pixels[779]
            );

            for (mode, actual_pixels) in &mode_outputs {
                let expected = cpu_matted_layer_over_background(
                    &doc,
                    &consumer_id,
                    &source_id,
                    &matte,
                    time,
                    mode,
                )
                .expect("CPU reference masks only the consumer before compositing");
                assert!(expected.pixels.iter().any(|pixel| pixel[3] > 0.0));
                for (index, (gpu, cpu)) in actual_pixels.iter().zip(&expected.pixels).enumerate() {
                    for channel in 0..4 {
                        assert!(
                            (gpu[channel] - cpu[channel]).abs() <= 3.0e-5,
                            "{input_kind} emitter, matte {mode}, pixel {index}, channel {channel}: GPU {} != CPU {}",
                            gpu[channel], cpu[channel]
                        );
                    }
                }
            }
            outputs_by_input.push(mode_outputs);
            crate::plugin_api::configure_external_effects(
                fixture.root.join("packages"),
                std::collections::BTreeSet::from(["com.aetherflow.builtin.particles".to_owned()]),
            )
            .unwrap();
        }

        // An unavailable or disabled package must refuse the GPU composition rather
        // than silently routing its particle pixels through the CPU renderer.
        let mut refusal_doc = crate::editor::blank();
        crate::editor::feature(&mut refusal_doc, "scene-3d.v1");
        crate::editor::feature(&mut refusal_doc, "object-transform-3d.v1");
        crate::editor::feature(&mut refusal_doc, "blend-mattes.v1");
        crate::editor::feature(&mut refusal_doc, "color-effects.v1");
        crate::editor::feature(&mut refusal_doc, "image-effects.v1");
        refusal_doc.composition_mut().width = 16;
        refusal_doc.composition_mut().height = 12;
        let (refusal_doc, consumer_id) = crate::primitives::add(&refusal_doc, "cube").unwrap();
        let (mut refusal_doc, source_id) = crate::primitives::add(&refusal_doc, "cube").unwrap();
        refusal_doc = crate::scene3d::add_camera(&refusal_doc).unwrap().0;
        refusal_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == consumer_id)
            .unwrap()
            .matte = Some(crate::document::TrackMatte {
            layer: source_id.clone(),
            mode: "alpha".into(),
        });
        let mut refusal_effect = crate::effects::default_effect("particles");
        refusal_effect.amount = 2.0;
        refusal_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == source_id)
            .unwrap()
            .effects = vec![refusal_effect];
        refusal_doc.validate().unwrap();
        for (packages, enabled) in [
            (
                fixture.root.join("packages"),
                std::collections::BTreeSet::new(),
            ),
            (
                fixture.root.join("empty"),
                std::collections::BTreeSet::new(),
            ),
        ] {
            crate::plugin_api::configure_external_effects(packages, enabled).unwrap();
            reset_cpu_pixel_path_counters();
            let failure = match at_time_gpu_cancelable(&refusal_doc, time, &|| false) {
                Err(failure) => failure,
                Ok(_) => panic!("unavailable particle package unexpectedly rendered"),
            };
            assert_eq!(failure.code, "GPU_PARTICLE_UNAVAILABLE");
            assert_eq!(cpu_pixel_path_counters(), CpuPixelPathCounters::default());
        }
        drop(outputs_by_input);
    }
}

fn resolve_particle_sprite_atlas(
    request: ParticleSpriteAtlasRequest<'_>,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::plugin_api::WorkerSpriteAtlas> {
    check_cancelled(cancelled)?;
    let ParticleSpriteAtlasRequest {
        doc,
        target_layer_id,
        effect,
        source,
        mode,
        start_frame,
        end_frame_exclusive,
        render_size: [render_width, render_height],
        time,
        depth,
    } = request;
    let total_frames = Time::wide(
        source.duration.num as i128 * source.fps.num as i128,
        source.duration.den as i128 * source.fps.den as i128,
    )?;
    let available_frames = total_frames
        .num
        .checked_add(total_frames.den - 1)
        .map(|value| value.div_euclid(total_frames.den))
        .ok_or_else(|| {
            error(
                "INVALID_VALUE",
                &source.id,
                "invalid precomposition duration",
            )
        })?;
    let start = start_frame.unwrap_or(0);
    let end = end_frame_exclusive.unwrap_or(available_frames);
    if start < 0 || end <= start || end > available_frames {
        return Err(error(
            "INVALID_VALUE",
            &source.id,
            "particle sprite frame range is invalid",
        ));
    }
    u64::try_from(end - start).map_err(|_| {
        error(
            "LIMIT_EXCEEDED",
            &source.id,
            "precomposition frame range is too large",
        )
    })?;
    let samples = if effect.curve_emitter.is_some() || effect.emitter_source.is_some() {
        let states = if effect.emitter_source.is_some() {
            crate::particle_emitter::states_at(
                doc,
                target_layer_id,
                effect,
                render_width,
                render_height,
                time,
            )
        } else {
            crate::particle_curve::states_at(
                doc,
                target_layer_id,
                effect,
                render_width,
                render_height,
                time,
            )
        };
        states
            .map_err(|message| error("PARTICLE_ERROR", &effect.kind, &message))?
            .iter()
            .map(|state| {
                state
                    .sample_at(time)
                    .map_err(|failure| error("PARTICLE_ERROR", &effect.kind, &failure.to_string()))?
                    .ok_or_else(|| error("PARTICLE_ERROR", &effect.kind, "dead curve particle"))
            })
            .collect::<Result<Vec<_>>>()?
    } else {
        crate::effects::particle_samples_for_sprite(effect, render_width, render_height, time)
            .map_err(|failure| error("PARTICLE_ERROR", &effect.kind, &failure.to_string()))?
    };
    let selected: Vec<i64> = samples
        .iter()
        .map(|sample| particle_sprite_frame_for_sample(mode, sample, start, end, source.fps, time))
        .collect::<Result<Vec<_>>>()?;
    if selected.iter().any(|frame| *frame < start || *frame >= end) {
        return Err(error(
            "INVALID_VALUE",
            &source.id,
            "particle sprite mode selected a frame outside its range",
        ));
    }
    let mut unique: Vec<i64> = selected.clone();
    unique.sort_unstable();
    unique.dedup();
    if unique.is_empty() {
        return Ok(crate::plugin_api::WorkerSpriteAtlas {
            frames: Vec::new(),
            particle_positions: Vec::new(),
            particle_frame_indices: Vec::new(),
        });
    }
    let source_pixels = (source.width as usize)
        .checked_mul(source.height as usize)
        .filter(|pixels| *pixels > 0)
        .ok_or_else(|| {
            error(
                "LIMIT_EXCEEDED",
                &source.id,
                "invalid precomposition dimensions",
            )
        })?;
    let aggregate = source_pixels
        .checked_mul(unique.len())
        .filter(|pixels| *pixels <= 1024 * 1024)
        .ok_or_else(|| {
            error(
                "LIMIT_EXCEEDED",
                &source.id,
                "particle sprite atlas exceeds the 1,048,576 pixel budget",
            )
        })?;
    let _ = aggregate;
    if unique.len() > 64 {
        return Err(error(
            "LIMIT_EXCEEDED",
            &source.id,
            "particle sprite request selects more than 64 unique frames",
        ));
    }
    let mut frames = Vec::with_capacity(unique.len());
    let mut child = doc.clone();
    child.active_composition = Some(source.id.clone());
    for frame in &unique {
        check_cancelled(cancelled)?;
        let frame_time = Time::wide(
            *frame as i128 * source.fps.den as i128,
            source.fps.num as i128,
        )?;
        let rendered = at_time_inner_cancelable(&child, frame_time, depth + 1, cancelled)?;
        if rendered.width != source.width
            || rendered.height != source.height
            || rendered.pixels.len() != source_pixels
        {
            return Err(error(
                "MEDIA_ERROR",
                &source.id,
                "precomposition sprite frame dimensions changed during rendering",
            ));
        }
        frames.push(crate::plugin_api::WorkerSprite {
            width: rendered.width,
            height: rendered.height,
            pixels: rendered.pixels,
        });
    }
    let frame_map: std::collections::BTreeMap<i64, u32> = unique
        .iter()
        .enumerate()
        .map(|(index, frame)| (*frame, index as u32))
        .collect();
    let particle_frame_indices = selected.iter().map(|frame| frame_map[frame]).collect();
    Ok(crate::plugin_api::WorkerSpriteAtlas {
        frames,
        particle_positions: samples.iter().map(|sample| sample.position).collect(),
        particle_frame_indices,
    })
}

pub(crate) struct GpuParticleSpriteInputs {
    pub(crate) samples: Vec<crate::particle_core::ParticleSample>,
    pub(crate) atlas: Option<crate::gpu_particles::ParticleSpriteTextureArray>,
    pub(crate) frame_indices: Option<Vec<u32>>,
    pub(crate) sprite_size: Option<[u32; 2]>,
}

pub(crate) fn resolve_gpu_particle_sprite_inputs(
    doc: &Document,
    target_layer_id: &str,
    effect: &crate::document::Effect,
    render_size: [u32; 2],
    time: Time,
    nesting_depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuParticleSpriteInputs> {
    use crate::document::ParticleSpriteSource;
    use crate::gpu_frame::GpuFrame;

    check_cancelled(cancelled)?;
    let samples = if effect
        .emitter_source
        .as_ref()
        .is_some_and(|binding| binding.precomp_frame.is_some())
    {
        let states = if effect
            .simulation_bake
            .as_ref()
            .is_some_and(|reference| reference.frozen)
        {
            crate::particle_emitter::states_at_cancelable(
                doc,
                target_layer_id,
                effect,
                render_size[0],
                render_size[1],
                time,
                nesting_depth,
                cancelled,
            )
        } else {
            crate::particle_emitter::unbound_precomp_states_at_cancelable(
                doc,
                target_layer_id,
                effect,
                render_size[0],
                render_size[1],
                time,
                cancelled,
            )
        }
        .map_err(|message| error("PARTICLE_ERROR", &effect.kind, &message))?;
        if effect
            .simulation_bake
            .as_ref()
            .is_some_and(|reference| reference.frozen)
        {
            particle_samples_from_states(&states, time, &effect.kind)?
        } else if states.is_empty() {
            Vec::new()
        } else {
            let states = crate::particle_emitter::bind_resident_precomp_states_cancelable(
                doc,
                target_layer_id,
                effect,
                states,
                render_size,
                nesting_depth,
                cancelled,
            )
            .map_err(|message| error("PARTICLE_ERROR", &effect.kind, &message))?;
            particle_samples_from_states(&states, time, &effect.kind)?
        }
    } else if effect.emitter_source.is_some() {
        crate::particle_emitter::states_at_cancelable(
            doc,
            target_layer_id,
            effect,
            render_size[0],
            render_size[1],
            time,
            nesting_depth,
            cancelled,
        )
        .map_err(|message| error("PARTICLE_ERROR", &effect.kind, &message))?
        .iter()
        .map(|state| {
            state
                .sample_at(time)
                .map_err(|failure| error("PARTICLE_ERROR", &effect.kind, &failure.to_string()))?
                .ok_or_else(|| error("PARTICLE_ERROR", &effect.kind, "dead image particle"))
        })
        .collect::<Result<Vec<_>>>()?
    } else if effect.curve_emitter.is_some() {
        crate::particle_curve::states_at(
            doc,
            target_layer_id,
            effect,
            render_size[0],
            render_size[1],
            time,
        )
        .map_err(|message| error("PARTICLE_ERROR", &effect.kind, &message))?
        .iter()
        .map(|state| {
            state
                .sample_at(time)
                .map_err(|failure| error("PARTICLE_ERROR", &effect.kind, &failure.to_string()))?
                .ok_or_else(|| error("PARTICLE_ERROR", &effect.kind, "dead curve particle"))
        })
        .collect::<Result<Vec<_>>>()?
    } else {
        crate::effects::particle_samples_for_sprite(effect, render_size[0], render_size[1], time)
            .map_err(|failure| error("PARTICLE_ERROR", &effect.kind, &failure.to_string()))?
    };
    let Some(source) = effect.sprite_source.as_ref() else {
        return Ok(GpuParticleSpriteInputs {
            samples,
            atlas: None,
            frame_indices: None,
            sprite_size: None,
        });
    };
    if samples.is_empty() {
        return Ok(GpuParticleSpriteInputs {
            samples,
            atlas: None,
            frame_indices: None,
            sprite_size: None,
        });
    }
    let (frames, selected): (Vec<GpuFrame>, Vec<u32>) = match source {
        ParticleSpriteSource::Image { asset_id } => {
            let item = doc
                .assets
                .iter()
                .find(|item| &item.id == asset_id)
                .ok_or_else(|| {
                    error(
                        "INVALID_REFERENCE",
                        &effect.kind,
                        "particle sprite image is missing",
                    )
                })?;
            if !matches!(item.kind.as_str(), "image" | "text" | "vector") {
                return Err(error(
                    "GPU_UNSUPPORTED",
                    &effect.kind,
                    "resident particle image sprites require raster images or supported SVG assets",
                ));
            }
            let path = item.path.as_deref().ok_or_else(|| {
                error(
                    "MEDIA_ERROR",
                    &effect.kind,
                    "particle sprite path is missing",
                )
            })?;
            let frame = if item.kind == "text" {
                if !std::path::Path::new(path)
                    .extension()
                    .and_then(|value| value.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
                {
                    return Err(error(
                        "GPU_UNSUPPORTED",
                        &effect.kind,
                        "resident text sprites require outlined SVG assets",
                    ));
                }
                let bytes = read_bounded_outlined_svg(std::path::Path::new(path), &effect.kind)?;
                crate::gpu_svg::render_outlined_svg(
                    &bytes,
                    time,
                    crate::precision::depth(doc) as u8,
                    crate::precision::hdr(doc),
                    cancelled,
                )?
            } else if item.kind == "vector" {
                let path = std::path::Path::new(path);
                let (frame, _source_key) = if crate::media::gpu_native_artwork_kind(path)
                    == Some(crate::media::GpuNativeArtworkKind::Vector)
                {
                    render_native_vector_source_gpu_cancelable(
                        path,
                        time,
                        crate::precision::depth(doc) as u8,
                        crate::precision::hdr(doc),
                        cancelled,
                    )?
                } else {
                    render_vector_source_gpu_cancelable(
                        path,
                        time,
                        crate::precision::depth(doc) as u8,
                        crate::precision::hdr(doc),
                        cancelled,
                    )?
                };
                frame
            } else {
                let (decoded, key) = crate::source_color::decode_for_item(doc, item, cancelled)
                .map_err(|failure| error("MEDIA_ERROR", &effect.kind, &failure.to_string()))?;
                let pixel_count = u64::from(decoded.width) * u64::from(decoded.height);
                if pixel_count == 0 || pixel_count > 1_048_576 {
                    return Err(error(
                        "LIMIT_EXCEEDED",
                        &effect.kind,
                        "particle sprite exceeds the 1,048,576 pixel budget",
                    ));
                }
                (*crate::gpu_media::upload_static_decoded_cached(
                    &key,
                    &decoded,
                    decoded.width,
                    decoded.height,
                    time,
                    crate::precision::depth(doc) as u8,
                    crate::precision::hdr(doc),
                )?)
                .clone()
            };
            let pixel_count = u64::from(frame.width()) * u64::from(frame.height());
            if pixel_count == 0 || pixel_count > 1_048_576 {
                return Err(error(
                    "LIMIT_EXCEEDED",
                    &effect.kind,
                    "particle sprite exceeds the 1,048,576 pixel budget",
                ));
            }
            (vec![frame], vec![0; samples.len()])
        }
        ParticleSpriteSource::Precomp {
            composition_id,
            frame_mode,
            start_frame,
            end_frame_exclusive,
        } => {
            if crate::effects::particle_system_version(effect) < 1 {
                return Err(error(
                    "UNSUPPORTED_FEATURE",
                    &effect.kind,
                    "sprite precompositions require particle system version 1 or newer",
                ));
            }
            let source = doc
                .compositions
                .iter()
                .find(|composition| composition.id == *composition_id)
                .ok_or_else(|| {
                    error(
                        "INVALID_REFERENCE",
                        &effect.kind,
                        "particle sprite precomposition is missing",
                    )
                })?;
            let total_frames = Time::wide(
                source.duration.num as i128 * source.fps.num as i128,
                source.duration.den as i128 * source.fps.den as i128,
            )?;
            let available = total_frames
                .num
                .checked_add(total_frames.den - 1)
                .map(|value| value.div_euclid(total_frames.den))
                .ok_or_else(|| {
                    error(
                        "INVALID_VALUE",
                        &effect.kind,
                        "invalid precomposition duration",
                    )
                })?;
            let start = start_frame.unwrap_or(0);
            let end = end_frame_exclusive.unwrap_or(available);
            if start < 0 || end <= start || end > available {
                return Err(error(
                    "INVALID_VALUE",
                    &effect.kind,
                    "particle sprite frame range is invalid",
                ));
            }
            let selected = samples
                .iter()
                .map(|sample| {
                    particle_sprite_frame_for_sample(
                        *frame_mode,
                        sample,
                        start,
                        end,
                        source.fps,
                        time,
                    )
                })
                .collect::<Result<Vec<_>>>()?;
            if selected.iter().any(|frame| *frame < start || *frame >= end) {
                return Err(error(
                    "INVALID_VALUE",
                    &effect.kind,
                    "particle sprite mode selected a frame outside its range",
                ));
            }
            let mut unique = selected.clone();
            unique.sort_unstable();
            unique.dedup();
            let pixels = u64::from(source.width) * u64::from(source.height);
            if unique.len() > 64
                || pixels == 0
                || pixels.saturating_mul(unique.len() as u64) > 1_048_576
            {
                return Err(error(
                    "LIMIT_EXCEEDED",
                    &effect.kind,
                    "particle sprite precomposition exceeds its frame or pixel budget",
                ));
            }
            let mut child = doc.clone();
            child.active_composition = Some(source.id.clone());
            let mut frames = Vec::with_capacity(unique.len());
            for frame in &unique {
                check_cancelled(cancelled)?;
                let child_time = Time::wide(
                    *frame as i128 * source.fps.den as i128,
                    source.fps.num as i128,
                )?;
                let rendered =
                    at_time_gpu_depth_cancelable(&child, child_time, nesting_depth + 1, cancelled)?;
                if [rendered.width(), rendered.height()] != [source.width, source.height] {
                    return Err(error(
                        "MEDIA_ERROR",
                        &effect.kind,
                        "precomposition sprite frame dimensions changed during rendering",
                    ));
                }
                frames.push(rendered);
            }
            let frame_map: std::collections::BTreeMap<i64, u32> = unique
                .iter()
                .enumerate()
                .map(|(index, frame)| (*frame, index as u32))
                .collect();
            let selected = selected
                .iter()
                .map(|frame| frame_map[frame])
                .collect::<Vec<_>>();
            (frames, selected)
        }
    };
    let sprite_size = [frames[0].width(), frames[0].height()];
    let atlas = crate::gpu_particles::sprite_frames_to_array(&frames, sprite_size)?;
    Ok(GpuParticleSpriteInputs {
        samples,
        atlas: Some(atlas),
        frame_indices: Some(selected),
        sprite_size: Some(sprite_size),
    })
}

fn particle_samples_from_states(
    states: &[crate::particle_core::ParticleState],
    time: Time,
    effect_id: &str,
) -> Result<Vec<crate::particle_core::ParticleSample>> {
    states
        .iter()
        .map(|state| {
            state
                .sample_at(time)
                .map_err(|failure| error("PARTICLE_ERROR", effect_id, &failure.to_string()))?
                .ok_or_else(|| error("PARTICLE_ERROR", effect_id, "dead particle state"))
        })
        .collect()
}

fn particle_sprite_frame_for_sample(
    mode: crate::document::ParticlePrecompFrameMode,
    sample: &crate::particle_core::ParticleSample,
    start: i64,
    end: i64,
    fps: Time,
    time: Time,
) -> Result<i64> {
    let frame_count = u64::try_from(end - start)
        .ok()
        .filter(|count| *count > 0)
        .ok_or_else(|| error("INVALID_VALUE", "particleSprite", "empty frame range"))?;
    Ok(match mode {
        crate::document::ParticlePrecompFrameMode::Fixed { frame } => frame,
        crate::document::ParticlePrecompFrameMode::RandomPerParticle => {
            let unit = crate::particle_core::property_unit(sample.id, 0x5350_5249_5445_4652);
            start + (unit * frame_count as f64).floor() as i64
        }
        crate::document::ParticlePrecompFrameMode::SequentialPerBirth => {
            start + (u64::from(sample.id.ordinal) % frame_count) as i64
        }
        crate::document::ParticlePrecompFrameMode::AgeRelativeLoop => {
            start + (exact_age_frames(time, sample.birth_time, fps)? % frame_count) as i64
        }
        crate::document::ParticlePrecompFrameMode::AgeRelativeHold => {
            start + exact_age_frames(time, sample.birth_time, fps)?.min(frame_count - 1) as i64
        }
    })
}

fn exact_age_frames(time: Time, birth: Time, fps: Time) -> Result<u64> {
    let age_num = time.num as i128 * birth.den as i128 - birth.num as i128 * time.den as i128;
    if age_num <= 0 {
        return Ok(0);
    }
    let numerator = age_num
        .checked_mul(fps.num as i128)
        .ok_or_else(|| error("TIME_OVERFLOW", "particleSprite", "sprite age overflow"))?;
    let denominator = (time.den as i128)
        .checked_mul(birth.den as i128)
        .and_then(|value| value.checked_mul(fps.den as i128))
        .filter(|value| *value > 0)
        .ok_or_else(|| {
            error(
                "TIME_OVERFLOW",
                "particleSprite",
                "sprite frame rate overflow",
            )
        })?;
    Ok((numerator / denominator).clamp(0, u64::MAX as i128) as u64)
}

fn at_time_unquantized_cancelable(
    doc: &Document,
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Image> {
    check_cancelled(cancelled)?;
    let solo_scope = evaluate::solo_render_scope(doc);
    let doc = solo_scope.as_ref().unwrap_or(doc);
    if depth >= 8 {
        return Err(error("LIMIT_EXCEEDED", "composition", "nesting limit"));
    }
    let t = time.validated()?;
    let c = doc.composition();
    if t.num < 0 || !t.compare(c.duration).is_lt() {
        return Err(error(
            "TIME_OUT_OF_RANGE",
            "time",
            "composition range is [0,duration)",
        ));
    }
    if crate::node_graph::active(doc) {
        return crate::node_graph::render_cancelable(doc, t, depth, cancelled);
    }
    if crate::motion_blur::active(doc) {
        return crate::motion_blur::render_cancelable(doc, t, depth, cancelled);
    }
    if crate::modifiers::active(doc) {
        let expanded = crate::modifiers::expand(doc, t)?;
        check_cancelled(cancelled)?;
        return at_time_unquantized_cancelable(&expanded, t, depth, cancelled);
    }
    if c.layers.iter().any(|l| {
        c.layer_order.contains(&l.id)
            && (l.blend != "normal"
                || l.matte.is_some()
                || l.effects.iter().any(crate::effects::extended)
                || l.effects.iter().any(|effect| {
                    effect.enabled
                        && (crate::gpu_effects::is_gpu_effect(&effect.kind)
                            || effect.kind==crate::rain_glass::KIND || is_gpu_particle_effect(&effect.kind))
                })
                || (crate::precision::depth(doc) != 32 && !l.effects.is_empty()))
    }) {
        return extended_composite_cancelable(doc, time, depth, cancelled);
    }
    let mut pixels = vec![[0.0_f32; 4]; c.width as usize * c.height as usize];
    let mut group = Vec::new();
    for id in &c.layer_order {
        check_cancelled(cancelled)?;
        let l = c.layers.iter().find(|l| &l.id == id).unwrap();
        if l.camera.is_some() {
            continue;
        }
        if l.scene_3d {
            group.push(l);
            continue;
        }
        if !group.is_empty() {
            crate::scene3d::composite(doc, &group, t, &mut pixels, depth)?;
            group.clear();
        }
        if !evaluate::layer_active(l, t) {
            continue;
        } // No effect inputs exist in this slice.
        if let Some(binding)=crate::render_3d_image::for_layer(doc,&c.id,&l.id) {
            let image=crate::render_3d_image::live_cpu(doc,&binding,t,cancelled)?;
            for (index,(dst,src)) in pixels.iter_mut().zip(image.pixels).enumerate(){
                if index.is_multiple_of(16_384){check_cancelled(cancelled)?;}
                blend_pixel(dst,src,&l.blend);crate::precision::pixel(doc,dst);
            }
            continue;
        }
        let source_time = evaluate::source_time(l, t)?;
        let (p, o) = evaluate::layer_values(l, t)?;
        let tr = evaluate::transform(l, t)?;
        let parented = crate::parenting::link(doc, &l.id).is_some();
        let world = crate::parenting::world(doc, l, t)?;
        let (size, color) = evaluate::material(doc, l);
        let nested = if let Some(source) = l
            .source
            .as_ref()
            .and_then(|id| doc.compositions.iter().find(|c| &c.id == id))
        {
            if !source_time.compare(source.duration).is_lt() {
                continue;
            }
            let child=crate::project_color::child_document(doc,&source.id);
            Some(at_time_inner_cancelable(
                &child,
                source_time,
                depth + 1,
                cancelled,
            )?)
        } else {
            None
        };
        let source = l
            .source
            .as_ref()
            .and_then(|id| doc.assets.iter().find(|a| &a.id == id));
        let authored_path_geometry = source.and_then(|item| item.path_geometry.as_ref());
        let evaluated_geometry = authored_path_geometry
            .map(|g|crate::shape_contents::instance_geometry_at(g,l,l.render_time.unwrap_or(t)))
            .transpose()?
            .flatten();
        let path_geometry = evaluated_geometry.as_deref();
        let path_style = if authored_path_geometry.is_some() {
            Some(evaluate::path_style(l, t)?.ok_or_else(|| {
                error(
                    "INVALID_DOCUMENT",
                    &l.id,
                    "path source is missing pathStyle",
                )
            })?)
        } else {
            None
        };
        if source.is_some_and(|s| {
            s.kind == "audio"
                || s.kind == "null"
                || s.duration.is_some_and(|d| source_time.seconds() >= d)
        }) {
            continue;
        }
        let roto = crate::roto::layer_matte(doc, l, t, false)?;
        let object = crate::rigging::evaluated_transform(doc,l,t)?;
        let raster = source
            .filter(|s| !matches!(s.kind.as_str(), "solid" | "shape"))
            .map(|s| if s.kind=="video"&&crate::video_input_color::explicit(doc,&s.id){Err(error("GPU_REQUIRED",&s.id,"Explicit raw video interpretation requires native GPU source conversion"))}else if crate::footage_time::frame_mix(doc,l) {
                crate::footage_time::reference_frame_mix(s,source_time)
            }else{crate::source_color::reference_raster(doc,s,source_time,object.as_ref())})
            .transpose()?;
        let a = (color[3] * o) as f32;
        let src = [
            (color[0] as f32) * a,
            (color[1] as f32) * a,
            (color[2] as f32) * a,
            a,
        ];
        let path_margin = path_style.as_ref().map_or(0., |style| {
            if style.stroke.enabled {
                style.stroke.width * style.stroke.miter_limit.max(1.) / 2. + 1.
            } else {
                0.
            }
        });
        let (path_min, path_max) = path_geometry.map_or(([0., 0.], size), |geometry| {
            let min = [0, 1].map(|axis| {
                geometry
                    .points
                    .iter()
                    .map(|point| point[axis])
                    .fold(0.0_f64, f64::min)
            });
            let max = [0, 1].map(|axis| {
                geometry
                    .points
                    .iter()
                    .map(|point| point[axis])
                    .fold(size[axis], f64::max)
            });
            (min, max)
        });
        let bounds_min = [path_min[0] - path_margin, path_min[1] - path_margin];
        let bounds_max = [path_max[0] + path_margin, path_max[1] + path_margin];
        let corners = [
            bounds_min,
            [bounds_max[0], bounds_min[1]],
            bounds_max,
            [bounds_min[0], bounds_max[1]],
        ]
        .map(|point| {
            if parented {
                crate::parenting::point(world, point)
            } else {
                evaluate::world(point, p, &tr)
            }
        });
        let [xmin, ymin, xmax, ymax] = crop_rect_from_corners(&corners, [c.width, c.height]);
        let mapping = crate::parenting::inverse(world)?;
        let original = evaluate::Mapping::new(p, tr);
        let mut coverage_world = world;
        coverage_world[4] -= xmin as f64;
        coverage_world[5] -= ymin as f64;
        let evaluated_masks = l
            .tracks
            .iter()
            .any(|track| crate::mask_animation::address(&track.property).is_some())
            .then(|| crate::mask_animation::evaluated_masks(l, t))
            .transpose()?;
        let masks = evaluated_masks.as_deref().unwrap_or(&l.masks);
        let vector_mask = crate::vector_coverage::mask_cancelable_with_masks(
            l,
            masks,
            size,
            coverage_world,
            xmax - xmin,
            ymax - ymin,
            cancelled,
        );
        check_cancelled(cancelled)?;
        let path_render = if let Some(style) = path_style {
            let masks = if let Some(geometry) = path_geometry {
                let masks = if !geometry.closed && style.fill_enabled
                    && source.is_some_and(|item| item.kind == "shape")
                {
                    let fill_geometry = crate::shape_contents::fill_geometry(geometry);
                    let mut fill_style = style.clone();
                    fill_style.stroke.enabled = false;
                    let mut stroke_style = style.clone();
                    stroke_style.fill_enabled = false;
                    crate::vector_coverage::path_masks_cancelable(
                        &fill_geometry, &fill_style, coverage_world, xmax - xmin,
                        ymax - ymin, cancelled,
                    ).and_then(|(fill, _)| {
                        crate::vector_coverage::path_masks_cancelable(
                            geometry, &stroke_style, coverage_world, xmax - xmin,
                            ymax - ymin, cancelled,
                        ).map(|(_, stroke)| (fill, stroke))
                    })
                } else {
                    crate::vector_coverage::path_masks_cancelable(
                        geometry, &style, coverage_world, xmax - xmin, ymax - ymin, cancelled,
                    )
                };
                let Some(masks) = masks else {
                    check_cancelled(cancelled)?;
                    return Err(error(
                        "LIMIT_EXCEEDED",
                        &l.id,
                        "path stroke exceeded raster complexity or allocation limits",
                    ));
                };
                masks
            } else {
                // A fully trimmed Shape still owns the path render route; it
                // must not fall back to its bounding rectangle.
                (None, None)
            };
            Some((style, masks))
        } else {
            None
        };
        for y in ymin..ymax {
            if (y - ymin).is_multiple_of(8) {
                check_cancelled(cancelled)?;
            }
            for x in xmin..xmax {
                let sample = [x as f64 + 0.5, y as f64 + 0.5];
                let [mut lx, mut ly] = if parented {
                    crate::parenting::point(mapping, sample)
                } else {
                    original.local(sample)
                };
                let coverage = vector_mask.as_ref().map_or(
                    if lx >= bounds_min[0]
                        && ly >= bounds_min[1]
                        && lx < bounds_max[0]
                        && ly < bounds_max[1]
                    {
                        1.
                    } else {
                        0.
                    },
                    |m| m.data()[((y - ymin) * (xmax - xmin) + x - xmin) as usize] as f32 / 255.,
                );
                if coverage > 0. || path_render.is_some() {
                    if let Some((style, (fill_mask, stroke_mask))) = &path_render {
                        let mask_index = ((y - ymin) * (xmax - xmin) + x - xmin) as usize;
                        // Path geometry owns its coverage and can extend outside the nominal
                        // source rectangle. Do not gate it on the legacy asset/shape mask.
                        let path_coverage = 1.0;
                        let mut layer_pixel = [0.; 4];
                        if style.fill_enabled {
                            if let Some(mask) = fill_mask {
                                let fill_coverage =
                                    path_coverage * mask.data()[mask_index] as f32 / 255.;
                                if fill_coverage > 0. {
                                    let a = color[3] as f32 * fill_coverage;
                                    blend_pixel(
                                        &mut layer_pixel,
                                        [
                                            color[0] as f32 * a,
                                            color[1] as f32 * a,
                                            color[2] as f32 * a,
                                            a,
                                        ],
                                        "normal",
                                    );
                                }
                            }
                        }
                        if let Some(mask) = stroke_mask {
                            let stroke_coverage =
                                path_coverage * mask.data()[mask_index] as f32 / 255.;
                            if stroke_coverage > 0. {
                                let mut stroke_color = style.stroke.color_linear.unwrap_or(color);
                                if style.stroke.color_linear.is_some() {
                                    crate::evaluate::effects_precision(
                                        &mut stroke_color,
                                        &l.effects,
                                        crate::precision::hdr(doc),
                                    );
                                }
                                let a = stroke_color[3] as f32 * stroke_coverage;
                                blend_pixel(
                                    &mut layer_pixel,
                                    [
                                        stroke_color[0] as f32 * a,
                                        stroke_color[1] as f32 * a,
                                        stroke_color[2] as f32 * a,
                                        a,
                                    ],
                                    "normal",
                                );
                            }
                        }
                        if let Some(matte) = &roto {
                            for channel in &mut layer_pixel {
                                *channel *= matte.sample([
                                    (lx / size[0]).clamp(0., 1.),
                                    (ly / size[1]).clamp(0., 1.),
                                ]) as f32;
                            }
                        }
                        let dst = &mut pixels[(y * c.width + x) as usize];
                        for channel in &mut layer_pixel {
                            *channel *= o as f32;
                        }
                        blend_pixel(dst, layer_pixel, &l.blend);
                        crate::precision::pixel(doc, dst);
                        continue;
                    }
                    lx = lx.clamp(0., (size[0] - 1e-9).max(0.));
                    ly = ly.clamp(0., (size[1] - 1e-9).max(0.));
                    let src = if let Some(image) = &nested {
                        let pixel = image.pixels
                            [ly.floor() as usize * image.width as usize + lx.floor() as usize];
                        let alpha = pixel[3] as f64;
                        let mut color = if alpha > 0. {
                            [
                                pixel[0] as f64 / alpha,
                                pixel[1] as f64 / alpha,
                                pixel[2] as f64 / alpha,
                                alpha,
                            ]
                        } else {
                            [0.; 4]
                        };
                        if let Some(m) = &roto {
                            color[3] *= m.sample([lx / size[0], ly / size[1]]);
                        }
                        evaluate::effects_precision(
                            &mut color,
                            &l.effects,
                            crate::precision::hdr(doc),
                        );
                        let a = (color[3] * o) as f32;
                        [
                            color[0] as f32 * a,
                            color[1] as f32 * a,
                            color[2] as f32 * a,
                            a,
                        ]
                    } else if let Some(image) = &raster {
                        let x = (lx / size[0] * image.width as f64)
                            .floor()
                            .clamp(0., image.width as f64 - 1.)
                            as usize;
                        let y = (ly / size[1] * image.height as f64)
                            .floor()
                            .clamp(0., image.height as f64 - 1.)
                            as usize;
                        let px = &image.rgba[(y * image.width as usize + x) * 4..][..4];
                        let mut color = [
                            srgb_linear(px[0]),
                            srgb_linear(px[1]),
                            srgb_linear(px[2]),
                            px[3] as f64 / 255.,
                        ];
                        if let Some(linear) = &image.linear {
                            color = linear[y * image.width as usize + x].map(f64::from);
                        }
                        if let Some(m) = &roto {
                            color[3] *= m.sample([lx / size[0], ly / size[1]]);
                        }
                        evaluate::effects_precision(
                            &mut color,
                            &l.effects,
                            crate::precision::hdr(doc),
                        );
                        let a = (color[3] * o) as f32;
                        [
                            color[0] as f32 * a,
                            color[1] as f32 * a,
                            color[2] as f32 * a,
                            a,
                        ]
                    } else {
                        src
                    };
                    let src = src.map(|channel| channel * coverage);
                    let a = src[3];
                    let dst = &mut pixels[(y * c.width + x) as usize];
                    for channel in 0..4 {
                        dst[channel] = src[channel] + dst[channel] * (1.0 - a);
                    }
                    crate::precision::pixel(doc, dst);
                }
            }
        }
    }
    if !group.is_empty() {
        crate::scene3d::composite(doc, &group, t, &mut pixels, depth)?;
    }
    Ok(Image {
        role: Default::default(),
        width: c.width,
        height: c.height,
        time: t,
        pixels,
    })
}

// These five modes are defined on the normalized overlap only. The source/
// backdrop nonoverlap terms keep their original linear HDR RGB.
fn expanded_blend(s: f32, d: f32, mode: &str) -> f32 {
    let s = s.clamp(0.,1.);
    let d = d.clamp(0.,1.);
    match mode {
        "soft-light" if s <= 0.5 => d - (1. - 2.*s)*d*(1.-d),
        "soft-light" => {
            let curve = if d <= 0.25 { ((16.*d-12.)*d+4.)*d } else { d.sqrt() };
            d + (2.*s-1.)*(curve-d)
        }
        "hard-light" if s <= 0.5 => 2.*s*d,
        "hard-light" => 1. - 2.*(1.-s)*(1.-d),
        "color-dodge" if d <= 0. => 0.,
        "color-dodge" if s >= 1. => 1.,
        "color-dodge" => (d/(1.-s)).min(1.),
        "color-burn" if d >= 1. => 1.,
        "color-burn" if s <= 0. => 0.,
        "color-burn" => 1. - ((1.-d)/s).min(1.),
        "exclusion" => s+d-2.*s*d,
        _ => unreachable!("unknown expanded blend"),
    }
}
pub(crate) fn blend_pixel(dst: &mut [f32; 4], src: [f32; 4], mode: &str) {
    let a = src[3];
    let b = dst[3];
    if mode == "normal" {
        for i in 0..4 {
            dst[i] = src[i] + dst[i] * (1. - a);
        }
        return;
    }
    for i in 0..3 {
        let s = if a > 0. { src[i] / a } else { 0. };
        let d = if b > 0. { dst[i] / b } else { 0. };
        let mixed = match mode {
            "multiply" => s * d,
            "screen" => s + d - s * d,
            "overlay" => {
                if d <= 0.5 {
                    2. * s * d
                } else {
                    1. - 2. * (1. - s) * (1. - d)
                }
            }
            "add" => (s + d).min(1.),
            "subtract" => (d - s).max(0.),
            "difference" => (d - s).abs(),
            "darken" => s.min(d),
            "lighten" => s.max(d),
            mode if crate::document::expanded_blend_mode(mode) => expanded_blend(s,d,mode),
            _ => s,
        };
        dst[i] = src[i] * (1. - b) + dst[i] * (1. - a) + a * b * mixed;
    }
    dst[3] = a + b * (1. - a);
}
fn matte_layer_cancelable(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    depth: usize,
    chain: usize,
    force_visible: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Image> {
    matte_layer_cancelable_with_override(
        doc,
        layer,
        time,
        MatteRenderContext {
            depth,
            chain,
            force_visible,
        },
        cancelled,
        None,
    )
}

#[derive(Clone, Copy)]
struct MatteRenderContext {
    depth: usize,
    chain: usize,
    force_visible: bool,
}

fn matte_layer_cancelable_with_override(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    context: MatteRenderContext,
    cancelled: &dyn Fn() -> bool,
    contributions: Option<&BTreeMap<&str, &LayerContribution<'_>>>,
) -> Result<Image> {
    check_cancelled(cancelled)?;
    if let Some(contribution) = contributions
        .and_then(|map| map.get(layer.id.as_str()))
        .filter(|contribution| contribution.composition_id == doc.composition().id)
    {
        validate_contribution_image(
            &contribution.image,
            doc.composition().width,
            doc.composition().height,
            time,
            &layer.id,
        )?;
        return Ok(contribution.image.clone());
    }
    if let Some(binding)=crate::render_3d_image::for_layer(doc,&doc.composition().id,&layer.id){return crate::render_3d_image::live_cpu(doc,&binding,time,cancelled);}
    if layer.kind == "null" || layer.light.is_some() {
        let c = doc.composition();
        return Ok(Image {
            role: Default::default(),
            width: c.width,
            height: c.height,
            time,
            pixels: vec![[0.; 4]; c.width as usize * c.height as usize],
        });
    }
    if context.chain >= 8 {
        return Err(error("LIMIT_EXCEEDED", &layer.id, "matte chain limit"));
    }
    let mut isolated = doc.clone();
    let mut source = layer.clone();
    let image_effects = source.effects.iter().any(crate::effects::extended)
        || source
            .effects
            .iter()
            .any(|effect| effect.enabled && crate::gpu_effects::is_gpu_effect(&effect.kind))
        || source
            .effects
            .iter()
            .any(|effect| effect.enabled && is_gpu_particle_effect(&effect.kind))
        || (crate::precision::depth(doc) != 32 && !source.effects.is_empty());
    if image_effects {
        source.effects.clear();
    }
    source.matte = None;
    source.blend = "normal".into();
    if context.force_visible {
        source.visible = true;
    }
    isolated.composition_mut().layer_order = vec![source.id.clone()];
    for l in &mut isolated.composition_mut().layers {
        l.matte = None;
        l.blend = "normal".into();
        if l.id == source.id {
            *l = source.clone();
        }
    }
    let mut image = at_time_inner_cancelable(&isolated, time, context.depth, cancelled)?;
    if image_effects {
        image.time = layer.render_time.unwrap_or(time);
        let mut effect_index = 0;
        while effect_index < layer.effects.len() {
            let effect = &layer.effects[effect_index];
            check_cancelled(cancelled)?;
            if effect.enabled && crate::gpu_effects::is_gpu_effect(&effect.kind) {
                let start = effect_index;
                effect_index += 1;
                while effect_index < layer.effects.len()
                    && layer.effects[effect_index].enabled
                    && crate::gpu_effects::is_gpu_effect(&layer.effects[effect_index].kind)
                {
                    effect_index += 1;
                }
                let batch = layer.effects[start..effect_index].to_vec();
                crate::gpu_effects::apply_chain(
                    &mut image,
                    &batch,
                    crate::precision::hdr(doc),
                    crate::precision::depth(doc),
                    cancelled,
                )
                .map_err(|failure| {
                    error("GPU_EFFECT_FAILED", &batch[0].kind, &failure.to_string())
                })?;
                check_cancelled(cancelled)?;
                continue;
            }
            reject_cpu_frame_worker(effect)?;
            let particle_gpu_shader = if effect.enabled {
                match gpu_particle_shader(&effect.kind) {
                    Ok(shader) => shader,
                    Err(_) if cancelled() => {
                        return Err(error(
                            "RENDER_SUPERSEDED",
                            "render",
                            "render was superseded by newer preview work",
                        ));
                    }
                    Err(failure) => return Err(failure),
                }
            } else {
                None
            };
            if effect.kind == "roto_brush" {
                if !effect.enabled {
                    effect_index += 1;
                    continue;
                }
                let evaluated = crate::effects::animated(effect, image.time);
                if let Some(matte) = crate::roto::layer_matte(doc, layer, time, false)? {
                    let inv =
                        crate::parenting::inverse(crate::parenting::world(doc, layer, time)?)?;
                    let (size, _) = evaluate::material(doc, layer);
                    for y in 0..image.height {
                        if y.is_multiple_of(8) {
                            check_cancelled(cancelled)?;
                        }
                        for x in 0..image.width {
                            let p = crate::parenting::point(inv, [x as f64 + 0.5, y as f64 + 0.5]);
                            let uv = [p[0] / size[0], p[1] / size[1]];
                            let m = if uv.iter().all(|v| *v >= 0. && *v < 1.) {
                                matte.sample(uv)
                            } else {
                                0.
                            };
                            let a = (1. - evaluated.amount + evaluated.amount * m) as f32;
                            for value in &mut image.pixels[(y * image.width + x) as usize] {
                                *value *= a;
                            }
                        }
                    }
                }
            } else {
                let mut particle_sprite_atlas = None;
                let particle_sprite = match &effect.sprite_source {
                    Some(crate::document::ParticleSpriteSource::Image { asset_id }) => {
                        let item = doc
                            .assets
                            .iter()
                            .find(|item| &item.id == asset_id)
                            .ok_or_else(|| {
                                error(
                                    "INVALID_REFERENCE",
                                    &layer.id,
                                    "particle sprite image is missing",
                                )
                            })?;
                        let raster = crate::source_color::reference_raster(doc, item, image.time, None)?;
                        let sprite_pixels = (raster.width as usize)
                            .checked_mul(raster.height as usize)
                            .filter(|count| (1..=1024 * 1024).contains(count))
                            .ok_or_else(|| {
                                error(
                                    "LIMIT_EXCEEDED",
                                    &layer.id,
                                    "particle sprite exceeds the 1,048,576 pixel limit",
                                )
                            })?;
                        let pixels = crate::mesh_texture::linear_pixels(&raster);
                        if pixels.len() != sprite_pixels {
                            return Err(error(
                                "MEDIA_ERROR",
                                &layer.id,
                                "decoded particle sprite dimensions do not match its pixels",
                            ));
                        }
                        Some(crate::plugin_api::WorkerSprite {
                            width: raster.width,
                            height: raster.height,
                            pixels,
                        })
                    }
                    Some(crate::document::ParticleSpriteSource::Precomp {
                        composition_id,
                        frame_mode,
                        start_frame,
                        end_frame_exclusive,
                    }) => {
                        let source = doc
                            .compositions
                            .iter()
                            .find(|composition| composition.id == *composition_id)
                            .ok_or_else(|| {
                                error(
                                    "INVALID_REFERENCE",
                                    &layer.id,
                                    "particle sprite precomposition is missing",
                                )
                            })?;
                        particle_sprite_atlas = Some(resolve_particle_sprite_atlas(
                            ParticleSpriteAtlasRequest {
                                doc,
                                target_layer_id: &layer.id,
                                effect,
                                source,
                                mode: *frame_mode,
                                start_frame: *start_frame,
                                end_frame_exclusive: *end_frame_exclusive,
                                render_size: [image.width, image.height],
                                time: image.time,
                                depth: context.depth,
                            },
                            &cancelled,
                        )?);
                        None
                    }
                    None => None,
                };
                let (curve_positions, appearance_samples, over_life_samples) = if effect
                    .particle_appearance
                    .is_some()
                    || effect.particle_over_life.is_some()
                {
                    let samples = if effect.emitter_source.is_some() {
                        crate::particle_emitter::states_at_cancelable(
                            doc,
                            &layer.id,
                            effect,
                            image.width,
                            image.height,
                            image.time,
                            context.depth,
                            &cancelled,
                        )
                        .map_err(|message| {
                            if cancelled() {
                                error(
                                    "RENDER_SUPERSEDED",
                                    "render",
                                    "render was superseded by newer preview work",
                                )
                            } else {
                                error("PARTICLE_ERROR", &effect.kind, &message)
                            }
                        })?
                        .into_iter()
                        .map(|state| {
                            state.sample_at(image.time).map_err(|failure| {
                                error("PARTICLE_ERROR", &effect.kind, &failure.to_string())
                            })
                        })
                        .collect::<Result<Vec<_>>>()?
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                    } else if effect.curve_emitter.is_some() {
                        crate::particle_curve::states_at(
                            doc,
                            &layer.id,
                            effect,
                            image.width,
                            image.height,
                            image.time,
                        )
                        .map_err(|message| {
                            if cancelled() {
                                error(
                                    "RENDER_SUPERSEDED",
                                    "render",
                                    "render was superseded by newer preview work",
                                )
                            } else {
                                error("PARTICLE_ERROR", &effect.kind, &message)
                            }
                        })?
                        .into_iter()
                        .map(|state| {
                            state.sample_at(image.time).map_err(|failure| {
                                error("PARTICLE_ERROR", &effect.kind, &failure.to_string())
                            })
                        })
                        .collect::<Result<Vec<_>>>()?
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                    } else {
                        crate::effects::particle_samples_for_sprite(
                            effect,
                            image.width,
                            image.height,
                            image.time,
                        )
                        .map_err(|failure| {
                            error("PARTICLE_ERROR", &effect.kind, &failure.to_string())
                        })?
                    };
                    let positions = samples.iter().map(|sample| sample.position).collect();
                    let appearance = effect
                        .particle_over_life
                        .is_none()
                        .then_some(effect.particle_appearance)
                        .flatten()
                        .map(|config| {
                            samples
                                .iter()
                                .map(|sample| config.sample(sample.id).quantized_for_worker())
                                .collect::<Vec<_>>()
                        });
                    let over_life = effect.particle_over_life.as_ref().map(|curves| {
                        samples
                            .iter()
                            .map(|sample| {
                                curves
                                    .resolve(
                                        effect.particle_appearance.map_or(
                                            crate::document::ParticleAppearanceSample {
                                                size_multiplier: 1.0,
                                                rotation_degrees: 0.0,
                                                color_multiplier: [1.0; 3],
                                            },
                                            |config| config.sample(sample.id),
                                        ),
                                        sample.normalized_age,
                                    )
                                    .quantized_for_worker()
                            })
                            .collect::<Vec<_>>()
                    });
                    (Some(positions), appearance, over_life)
                } else if effect.curve_emitter.is_some() || effect.emitter_source.is_some() {
                    let positions = if effect.emitter_source.is_some() {
                        crate::particle_emitter::positions_at_cancelable(
                            doc,
                            &layer.id,
                            effect,
                            image.width,
                            image.height,
                            image.time,
                            context.depth,
                            &cancelled,
                        )
                    } else {
                        crate::particle_curve::positions_at(
                            doc,
                            &layer.id,
                            effect,
                            image.width,
                            image.height,
                            image.time,
                        )
                    }
                    .map_err(|message| {
                        if cancelled() {
                            error(
                                "RENDER_SUPERSEDED",
                                "render",
                                "render was superseded by newer preview work",
                            )
                        } else {
                            error("PARTICLE_ERROR", &effect.kind, &message)
                        }
                    })?;
                    (Some(positions), None, None)
                } else {
                    (None, None, None)
                };
                if let Some(shader) = particle_gpu_shader.as_ref() {
                    render_gpu_particle_effect(
                        doc,
                        effect,
                        &mut image,
                        &shader.source,
                        shader.supports_pixel_center_clip_v1,
                        particle_sprite.as_ref(),
                        particle_sprite_atlas.as_ref(),
                        curve_positions.as_deref(),
                        appearance_samples.as_deref(),
                        over_life_samples.as_deref(),
                        &cancelled,
                    )?;
                    effect_index += 1;
                    continue;
                }
                let apply = crate::effects::try_apply_precision_with_resolved_over_life_payload(
                    &mut image,
                    std::slice::from_ref(effect),
                    crate::precision::hdr(doc),
                    particle_sprite.as_ref(),
                    particle_sprite_atlas.as_ref(),
                    curve_positions.as_deref(),
                    appearance_samples.as_deref(),
                    over_life_samples.as_deref(),
                );
                apply.map_err(|failure| {
                    let message = failure.to_string();
                    error("EFFECT_PLUGIN_FAILED", &effect.kind, &message)
                })?;
                check_cancelled(cancelled)?;
            }
            crate::precision::image(doc, &mut image);
            effect_index += 1;
        }
    }
    if let Some(matte) = &layer.matte {
        let source = doc
            .composition()
            .layers
            .iter()
            .find(|l| l.id == matte.layer)
            .ok_or_else(|| error("INVALID_REFERENCE", &matte.layer, "matte missing"))?;
        // Replacement is intentionally top-level only. A layer's matte
        // references continue to sample their canonical source so binding
        // an override cannot silently change another layer's appearance.
        let mask = matte_layer_cancelable_with_override(
            doc,
            source,
            time,
            MatteRenderContext {
                chain: context.chain + 1,
                force_visible: true,
                ..context
            },
            cancelled,
            None,
        )?;
        check_cancelled(cancelled)?;
        for (pixel, mask) in image.pixels.iter_mut().zip(mask.pixels) {
            let value = if matte.mode.starts_with("luma") {
                mask[0] * 0.2126 + mask[1] * 0.7152 + mask[2] * 0.0722
            } else {
                mask[3]
            };
            let value = if matte.mode.ends_with("inverted") {
                1. - value
            } else {
                value
            };
            for channel in pixel {
                *channel *= value.clamp(0., 1.);
            }
        }
        check_cancelled(cancelled)?;
    }
    Ok(image)
}
fn extended_composite_cancelable(
    doc: &Document,
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Image> {
    extended_composite_cancelable_with_override(doc, time, depth, cancelled, None)
}

fn extended_composite_cancelable_with_override(
    doc: &Document,
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
    contributions: Option<&BTreeMap<&str, &LayerContribution<'_>>>,
) -> Result<Image> {
    check_cancelled(cancelled)?;
    if !crate::render_3d_image::active(doc)&&contributions.is_none_or(BTreeMap::is_empty) && crate::gpu_chroma::eligible(doc) {
        if let Ok(image) = crate::gpu_chroma::composite(doc, time, depth) {
            check_cancelled(cancelled)?;
            return Ok(image);
        }
    }
    if crate::gpu_context::shared().is_ok() {
        return extended_gpu_composite_cancelable_with_override(
            doc,
            time,
            depth,
            cancelled,
            contributions,
        );
    }
    let c = doc.composition();
    if time.num < 0 || !time.compare(c.duration).is_lt() {
        return Err(error(
            "TIME_OUT_OF_RANGE",
            "time",
            "composition range is [0,duration)",
        ));
    }
    let mut pixels = vec![[0.; 4]; c.width as usize * c.height as usize];
    let mut group = vec![];
    for id in &c.layer_order {
        check_cancelled(cancelled)?;
        let layer = c.layers.iter().find(|l| &l.id == id).unwrap();
        if layer.scene_3d
            && layer.matte.is_none()
            && layer.blend == "normal"
            && (!(layer.effects.iter().any(crate::effects::extended)
                || layer.effects.iter().any(|effect| {
                    effect.enabled
                        && (crate::gpu_effects::is_gpu_effect(&effect.kind)
                            || effect.kind==crate::rain_glass::KIND || is_gpu_particle_effect(&effect.kind))
                }))
                || !layer
                    .source
                    .as_ref()
                    .is_some_and(|id| doc.assets.iter().any(|a| &a.id == id && a.kind == "mesh")))
        {
            group.push(layer);
            continue;
        }
        if !group.is_empty() {
            crate::scene3d::composite(doc, &group, time, &mut pixels, depth)?;
            group.clear();
        }
        if !evaluate::layer_active(layer, time) {
            continue;
        }
        let image = matte_layer_cancelable_with_override(
            doc,
            layer,
            time,
            MatteRenderContext {
                depth,
                chain: 0,
                force_visible: false,
            },
            cancelled,
            contributions,
        )?;
        for (index, (dst, src)) in pixels.iter_mut().zip(image.pixels).enumerate() {
            if index.is_multiple_of(16_384) {
                check_cancelled(cancelled)?;
            }
            blend_pixel(dst, src, &layer.blend);
            crate::precision::pixel(doc, dst);
        }
    }
    if !group.is_empty() {
        crate::scene3d::composite(doc, &group, time, &mut pixels, depth)?;
    }
    Ok(Image {
        role: Default::default(),
        width: c.width,
        height: c.height,
        time,
        pixels,
    })
}

fn extended_gpu_composite_cancelable_with_override(
    doc: &Document,
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
    contributions: Option<&BTreeMap<&str, &LayerContribution<'_>>>,
) -> Result<Image> {
    let composition = doc.composition();
    let precision_depth = crate::precision::depth(doc) as u8;
    let hdr = crate::precision::hdr(doc);
    let mut canvas = Some(crate::gpu_compositor::GpuCanvas::new(
        composition.width,
        composition.height,
        time,
        precision_depth,
        hdr,
    )?);
    let mut cpu_pixels = vec![[0.; 4]; composition.width as usize * composition.height as usize];
    let mut scene_group = Vec::new();
    for id in &composition.layer_order {
        check_cancelled(cancelled)?;
        let layer = composition
            .layers
            .iter()
            .find(|layer| &layer.id == id)
            .unwrap();
        if layer.scene_3d
            && layer.matte.is_none()
            && layer.blend == "normal"
            && (!(layer.effects.iter().any(crate::effects::extended)
                || layer.effects.iter().any(|effect| {
                    effect.enabled
                        && (crate::gpu_effects::is_gpu_effect(&effect.kind)
                            || effect.kind==crate::rain_glass::KIND || is_gpu_particle_effect(&effect.kind))
                }))
                || !layer.source.as_ref().is_some_and(|id| {
                    doc.assets
                        .iter()
                        .any(|asset| &asset.id == id && asset.kind == "mesh")
                }))
        {
            scene_group.push(layer);
            continue;
        }
        if !scene_group.is_empty() {
            let image = canvas
                .take()
                .expect("GPU canvas exists")
                .finish()?
                .readback_image()?;
            cpu_pixels = image.pixels;
            crate::scene3d::composite(doc, &scene_group, time, &mut cpu_pixels, depth)?;
            let updated = Image {
                role: ImageRole::Color,
                width: composition.width,
                height: composition.height,
                time,
                pixels: std::mem::take(&mut cpu_pixels),
            };
            canvas = Some(crate::gpu_compositor::GpuCanvas::from_image(
                &updated,
                precision_depth,
                hdr,
            )?);
            scene_group.clear();
        }
        if !evaluate::layer_active(layer, time) {
            continue;
        }
        if layer.kind == "adjustment" {
            apply_adjustment(
                doc,
                canvas.as_mut().expect("GPU canvas exists"),
                layer,
                time,
                RenderTarget::full(composition),
                cancelled,
            )?;
            continue;
        }
        if let Some(frame) = gpu_layer_frame_with_matte_target_depth(
            doc,
            layer,
            time,
            depth,
            RenderTarget::full(composition),
            cancelled,
        )? {
            canvas.as_mut().expect("GPU canvas exists").blend_frame(
                &frame,
                &layer.blend,
                cancelled,
            )?;
            continue;
        }
        let image = matte_layer_cancelable_with_override(
            doc,
            layer,
            time,
            MatteRenderContext {
                depth,
                chain: 0,
                force_visible: false,
            },
            cancelled,
            contributions,
        )?;
        canvas
            .as_mut()
            .expect("GPU canvas exists")
            .blend_image(&image, &layer.blend, cancelled)?;
    }
    if !scene_group.is_empty() {
        let image = canvas
            .take()
            .expect("GPU canvas exists")
            .finish()?
            .readback_image()?;
        cpu_pixels = image.pixels;
        crate::scene3d::composite(doc, &scene_group, time, &mut cpu_pixels, depth)?;
        let updated = Image {
            role: ImageRole::Color,
            width: composition.width,
            height: composition.height,
            time,
            pixels: std::mem::take(&mut cpu_pixels),
        };
        canvas = Some(crate::gpu_compositor::GpuCanvas::from_image(
            &updated,
            precision_depth,
            hdr,
        )?);
    }
    canvas
        .expect("GPU canvas exists")
        .finish()?
        .readback_image()
}
/// Build a device-resident, composition-sized contribution for an ordinary
/// file raster or solid whose enabled effect stack is entirely GPU-backed.
/// The affine source stage runs before effects to preserve current semantics.
#[cfg(test)]
pub(crate) fn gpu_layer_frame(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<crate::gpu_frame::GpuFrame>> {
    gpu_layer_frame_depth(
        doc,
        layer,
        time,
        0,
        RenderTarget::full(doc.composition()),
        cancelled,
    )
}

struct GpuLayerMaskCropContext<'a> {
    geometry: Option<&'a crate::document::PathGeometryV1>,
    style: Option<&'a crate::document::PathStyleV1>,
    size: [f64; 2],
    world: [f64; 6],
    position: [f64; 2],
    local_transform: &'a crate::document::Transform,
    parented: bool,
    direct_target: bool,
    target: RenderTarget,
    canvas: [u32; 2],
}

fn gpu_layer_mask_crop_rect(context: GpuLayerMaskCropContext<'_>) -> Result<[u32; 4]> {
    let GpuLayerMaskCropContext {
        geometry,
        style,
        size,
        world,
        position,
        local_transform,
        parented,
        direct_target,
        target,
        canvas,
    } = context;
    let margin = style.map_or(0.0, |style| {
        if style.stroke.enabled {
            style.stroke.width * style.stroke.miter_limit.max(1.0) / 2.0 + 1.0
        } else {
            0.0
        }
    });
    let (minimum, maximum) = geometry.map_or(([0.0, 0.0], size), |geometry| {
        let minimum = [0, 1].map(|axis| {
            geometry
                .points
                .iter()
                .map(|point| point[axis])
                .fold(0.0_f64, f64::min)
        });
        let maximum = [0, 1].map(|axis| {
            geometry
                .points
                .iter()
                .map(|point| point[axis])
                .fold(size[axis], f64::max)
        });
        (minimum, maximum)
    });
    let minimum = [minimum[0] - margin, minimum[1] - margin];
    let maximum = [maximum[0] + margin, maximum[1] + margin];
    let corners = [
        minimum,
        [maximum[0], minimum[1]],
        maximum,
        [minimum[0], maximum[1]],
    ]
    .map(|point| {
        let world_point = if parented {
            crate::parenting::point(world, point)
        } else {
            evaluate::world(point, position, local_transform)
        };
        if direct_target {
            let scale = target.axis_pixel_control_scale();
            [world_point[0] * scale[0], world_point[1] * scale[1]]
        } else {
            world_point
        }
    });
    Ok(crop_rect_from_corners(&corners, canvas))
}

fn crop_rect_from_corners(corners: &[[f64; 2]; 4], canvas: [u32; 2]) -> [u32; 4] {
    let xmin = corners
        .iter()
        .map(|point| point[0])
        .fold(f64::INFINITY, f64::min)
        .floor()
        .clamp(0.0, canvas[0] as f64) as u32;
    let xmax = corners
        .iter()
        .map(|point| point[0])
        .fold(f64::NEG_INFINITY, f64::max)
        .ceil()
        .clamp(0.0, canvas[0] as f64) as u32;
    let ymin = corners
        .iter()
        .map(|point| point[1])
        .fold(f64::INFINITY, f64::min)
        .floor()
        .clamp(0.0, canvas[1] as f64) as u32;
    let ymax = corners
        .iter()
        .map(|point| point[1])
        .fold(f64::NEG_INFINITY, f64::max)
        .ceil()
        .clamp(0.0, canvas[1] as f64) as u32;
    [xmin, ymin, xmax, ymax]
}

fn turbulence_domain_from_inverse(
    inverse: [f64; 6],
    local_extent: [f64; 2],
    target: RenderTarget,
) -> crate::gpu_effects::TurbulenceDomain {
    let [sx, sy] = target.authored_per_pixel();
    let [a, b, c, d, tx, ty] = inverse;
    crate::gpu_effects::TurbulenceDomain {
        local_from_target: [
            a * sx,
            b * sx,
            c * sy,
            d * sy,
            tx + 0.5 * (a * sx + c * sy) - 0.5,
            ty + 0.5 * (b * sx + d * sy) - 0.5,
        ],
        local_extent,
    }
}

/// Resolve the authored 2D pixel domain for a graph effect that still carries
/// one layer's provenance. Merged Image values deliberately have no domain.
pub(crate) fn turbulence_domain_for_layer(
    doc: &Document,
    composition_id: &str,
    layer_id: &str,
    time: Time,
    target: RenderTarget,
) -> Result<Option<crate::gpu_effects::TurbulenceDomain>> {
    if composition_id != doc.composition().id.as_str() {
        return Err(error(
            "INVALID_GRAPH",
            layer_id,
            "layer-local turbulence domain belongs to a different composition",
        ));
    }
    let Some(layer) = doc
        .composition()
        .layers
        .iter()
        .find(|layer| layer.id == layer_id)
    else {
        return Err(error(
            "MISSING_OBJECT",
            layer_id,
            "layer-local turbulence domain source layer is missing",
        ));
    };
    if layer.scene_3d {
        return Ok(None);
    }
    if layer.camera.is_some() || layer.light.is_some() {
        return Err(error(
            "UNSUPPORTED_LAYER_CONTRIBUTION",
            layer_id,
            "camera and light graph contributions have no 2D layer-local domain",
        ));
    }
    let effect_time = layer.render_time.unwrap_or(time);
    let world = crate::parenting::world(doc, layer, effect_time)?;
    let inverse = crate::parenting::inverse(world)?;
    let (local_extent, _) = evaluate::source_material(doc, layer);
    Ok(Some(turbulence_domain_from_inverse(
        inverse,
        local_extent,
        target,
    )))
}

#[cfg(test)]
mod turbulence_domain_mapping_tests {
    use super::{turbulence_domain_from_inverse, RenderTarget};

    #[test]
    fn local_domain_maps_anisotropic_reduced_target_pixel_centers() {
        let doc = crate::editor::blank();
        let mut authored = doc.composition().clone();
        authored.width = 21;
        authored.height = 13;
        let target = RenderTarget::for_composition(&authored, 2).unwrap();
        let domain =
            turbulence_domain_from_inverse([1.0, 0.0, 0.0, 1.0, -4.0, -2.0], [8.0, 6.0], target);
        let [sx, sy] = target.authored_per_pixel();
        assert_eq!(domain.local_from_target[0], sx);
        assert_eq!(domain.local_from_target[3], sy);
        let [a, b, c, d, tx, ty] = domain.local_from_target;
        let gid = [2.0, 1.0];
        let mapped = [a * gid[0] + c * gid[1] + tx, b * gid[0] + d * gid[1] + ty];
        let expected = [
            (gid[0] + 0.5) * sx - 4.0 - 0.5,
            (gid[1] + 0.5) * sy - 2.0 - 0.5,
        ];
        for (actual, expected) in mapped.into_iter().zip(expected) {
            assert!((actual - expected).abs() < 1.0e-12);
        }
    }

    #[test]
    fn odd_composition_reduced_extents_map_pixel_centers_for_q2_and_q4() {
        let doc = crate::editor::blank();
        let mut authored = doc.composition().clone();
        authored.width = 129;
        authored.height = 97;
        for divisor in [2, 4] {
            let target = RenderTarget::for_composition(&authored, divisor).unwrap();
            let inverse = [0.0, -1.0, 1.0, 0.0, 32.0, 64.0];
            let domain = turbulence_domain_from_inverse(inverse, [80.0, 48.0], target);
            let [sx, sy] = target.authored_per_pixel();
            let gid = [17.0, 9.0];
            let [a, b, c, d, tx, ty] = domain.local_from_target;
            let actual = [a * gid[0] + c * gid[1] + tx, b * gid[0] + d * gid[1] + ty];
            let authored_center = [(gid[0] + 0.5) * sx, (gid[1] + 0.5) * sy];
            let expected = [
                authored_center[1] + 32.0 - 0.5,
                -authored_center[0] + 64.0 - 0.5,
            ];
            for (actual, expected) in actual.into_iter().zip(expected) {
                assert!((actual - expected).abs() < 1.0e-12);
            }
            assert_eq!(domain.local_extent, [80.0, 48.0]);
        }
    }

    #[test]
    fn missing_or_mismatched_layer_provenance_is_not_canvas_fallback() {
        let doc = crate::editor::blank();
        let target = RenderTarget::full(doc.composition());
        let time = crate::document::Time::new(0, 24).unwrap();
        let composition_id = doc.composition().id.clone();
        let missing = super::turbulence_domain_for_layer(
            &doc,
            &composition_id,
            "missing-layer",
            time,
            target,
        )
        .unwrap_err();
        assert_eq!(missing.code, "MISSING_OBJECT");
        let mismatched = super::turbulence_domain_for_layer(
            &doc,
            "other-composition",
            "missing-layer",
            time,
            target,
        )
        .unwrap_err();
        assert_eq!(mismatched.code, "INVALID_GRAPH");
    }

    #[test]
    fn identity_full_resolution_domain_preserves_existing_pixel_indices() {
        let doc = crate::editor::blank();
        let target = RenderTarget::full(doc.composition());
        let domain = turbulence_domain_from_inverse(
            crate::parenting::IDENTITY,
            [target.authored[0] as f64, target.authored[1] as f64],
            target,
        );
        assert_eq!(domain.local_from_target, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    }
}

pub(crate) fn is_turbulence_noise_effect(effect: &crate::document::Effect) -> bool {
    matches!(
        effect.kind.as_str(),
        "turbulence_noise" | "com.aetherflow.builtin.turbulence-noise"
    )
}

pub(crate) fn effect_uses_layer_space(effect: &crate::document::Effect) -> bool {
    is_turbulence_noise_effect(effect) || crate::effects::uses_layer_space(&effect.kind)
}

pub(crate) fn gpu_layer_frame_depth(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    nesting_depth: usize,
    target: RenderTarget,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<crate::gpu_frame::GpuFrame>> {
    Ok(gpu_layer_frame_depth_inner(doc, layer, time, nesting_depth, target, cancelled, None)?.0)
}

fn gpu_layer_frame_depth_inner(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    nesting_depth: usize,
    target: RenderTarget,
    cancelled: &dyn Fn() -> bool,
    mut terminal_canvas: Option<&mut crate::gpu_compositor::GpuCanvas>,
) -> Result<(Option<crate::gpu_frame::GpuFrame>, bool)> {
    if let Some(binding)=crate::render_3d_image::for_layer(doc,&doc.composition().id,&layer.id){
        let frame=crate::render_3d_image::live_gpu(doc,&binding,time,target.extent,cancelled)?;return Ok((Some(frame),false));
    }
    if layer.effects.iter().any(|e|e.enabled && e.kind==crate::volume_instance::KIND){
        let frame=crate::volume_instance::render(doc,layer,time,target.extent,cancelled)?;
        return Ok((Some(frame),false));
    }
    if layer.scene_3d
        || layer.camera.is_some()
        || layer.light.is_some()
        || layer.matte.is_some()
        || !layer.modifiers.is_empty()
    {
        return Ok((None, false));
    }
    let mut enabled = layer.effects.iter().filter(|effect| effect.enabled);
    if enabled.any(|effect| {
        effect.kind != "roto_brush"
            && !crate::gpu_effects::is_gpu_effect(&effect.kind)
            && effect.kind!=crate::rain_glass::KIND && !is_gpu_particle_effect(&effect.kind)
    }) {
        return Ok((None, false));
    }
    let asset = layer
        .source
        .as_deref()
        .and_then(|asset_id| doc.assets.iter().find(|asset| asset.id == asset_id));
    if asset.is_some_and(|asset| asset.kind == "audio") {
        return Ok((None, true));
    }
    let nested = layer
        .source
        .as_deref()
        .and_then(|source_id| doc.compositions.iter().find(|comp| comp.id == source_id));
    let authored_vector_geometry = asset.and_then(|asset| asset.path_geometry.as_ref());
    let evaluated_vector_geometry = authored_vector_geometry
        .map(|g|crate::shape_contents::instance_geometry_at(g,layer,layer.render_time.unwrap_or(time)))
        .transpose()?
        .flatten();
    let vector_geometry = evaluated_vector_geometry.as_deref();
    let outlined_text_path = asset.and_then(|asset| {
        if asset.kind != "text"
            || asset.path_geometry.is_some()
            || asset.primitive.is_some()
            || asset.shape.is_some()
        {
            return None;
        }
        let path = asset.path.as_deref()?;
        std::path::Path::new(path)
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
            .then_some(path)
    });
    let imported_vector_path = asset.and_then(|asset| {
        if asset.kind != "vector"
            || asset.path_geometry.is_some()
            || asset.primitive.is_some()
            || asset.shape.is_some()
        {
            return None;
        }
        let path = asset.path.as_deref()?;
        std::path::Path::new(path)
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
            .then_some(path)
    });
    let native_vector_artwork_path = asset.and_then(|asset| {
        if !matches!(asset.kind.as_str(), "image" | "vector")
            || asset.path_geometry.is_some()
            || asset.primitive.is_some()
            || asset.shape.is_some()
        {
            return None;
        }
        let path = asset.path.as_deref()?;
        (crate::media::gpu_native_artwork_kind(std::path::Path::new(path))
            == Some(crate::media::GpuNativeArtworkKind::Vector))
        .then_some(path)
    });
    let solid =
        nested.is_none() && asset.map_or(layer.kind == "solid", |asset| asset.kind == "solid");
    let path = if solid
        || nested.is_some()
        || authored_vector_geometry.is_some()
        || outlined_text_path.is_some()
        || imported_vector_path.is_some()
        || native_vector_artwork_path.is_some()
    {
        None
    } else {
        let Some(asset) = asset else {
            return Ok((None, false));
        };
        if !matches!(asset.kind.as_str(), "image" | "video")
            || asset.path_geometry.is_some()
            || asset.primitive.is_some()
            || asset.shape.is_some()
        {
            return Ok((None, false));
        }
        let Some(path) = asset.path.as_deref() else {
            return Ok((None, false));
        };
        let extension = std::path::Path::new(path)
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let supported_extension = if asset.kind == "video" {
            matches!(
                extension.as_str(),
                "mov" | "mp4" | "m4v" | "avi" | "mkv" | "webm"
            )
        } else {
            matches!(
                extension.as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "tif" | "tiff" | "bmp" | "webp" | "exr" | "psd"
            )
        };
        if !supported_extension {
            return Ok((None, false));
        }
        Some(path)
    };
    if cancelled() {
        return Err(error(
            "RENDER_SUPERSEDED",
            "render",
            "render was superseded by newer preview work",
        ));
    }
    let effect_time = layer.render_time.unwrap_or(time);
    let source_time = evaluate::source_time(layer, effect_time)?;
    let depth = crate::precision::depth(doc) as u8;
    let hdr = crate::precision::hdr(doc);
    let dynamic_text=crate::text_animation::outline_at(doc,layer,effect_time,cancelled)?;
    let mut world = crate::parenting::world(doc, layer, effect_time)?;
    if let Some(outline)=dynamic_text.as_ref() {
        world=crate::parenting::multiply(world,[1.,0.,0.,1.,outline.offset[0],outline.offset[1]]);
    }
    let inverse = crate::parenting::inverse(world)?;
    let direct_target = authored_vector_geometry.is_none() && (nested.is_none() || target.divisor > 1);
    let output_extent = if direct_target {
        target.extent
    } else {
        [doc.composition().width, doc.composition().height]
    };
    let effect_target = if direct_target {
        target
    } else {
        RenderTarget::full(doc.composition())
    };
    let target_world = if direct_target {
        scale_world_for_target(world, target)
    } else {
        world
    };
    let target_inverse = if direct_target {
        scale_inverse_for_target(inverse, target)
    } else {
        inverse
    };
    // The resident source is prepared before the GPU effect chain below, so
    // start from raw authored source values rather than CPU-evaluated pixels.
    let (mut size, color) = evaluate::source_material(doc, layer);
    if let Some(outline)=dynamic_text.as_ref(){size=outline.size;}
    let turbulence_domain = layer
        .effects
        .iter()
        .any(|effect| effect.enabled && effect_uses_layer_space(effect))
        .then(|| turbulence_domain_from_inverse(inverse, size, effect_target));
    let opacity = evaluate::layer_values(layer, effect_time)?.1;
    let mut frame = if authored_vector_geometry.is_some() {
        let style = evaluate::path_style(layer, effect_time)?.ok_or_else(|| {
            error(
                "INVALID_DOCUMENT",
                &layer.id,
                "path source is missing pathStyle",
            )
        })?;
        let template = crate::gpu_compositor::GpuCanvas::new(
            doc.composition().width,
            doc.composition().height,
            effect_time,
            32,
            hdr,
        )?
        .finish()?;
        let mut path_layer = template.clone();
        if let Some(geometry) = vector_geometry.filter(|geometry| {
            style.fill_enabled
                && (geometry.closed || asset.is_some_and(|item| item.kind == "shape"))
        }) {
            let fill_geometry = crate::shape_contents::fill_geometry(geometry);
            let coverage =
                crate::gpu_vector::path_fill_coverage(&template, &fill_geometry, world, cancelled)?;
            let fill = crate::gpu_vector::paint_coverage(
                &template,
                &coverage,
                [
                    color[0] as f32,
                    color[1] as f32,
                    color[2] as f32,
                    color[3] as f32,
                ],
                cancelled,
            )?;
            path_layer =
                crate::gpu_graph_ops::composite(&path_layer, &fill, "normal", 32, hdr, cancelled)?;
        }
        if let Some(geometry) = vector_geometry.filter(|_| style.stroke.enabled && style.stroke.width > 0.) {
            let coverage = crate::gpu_vector::path_stroke_coverage(
                &template, geometry, &style, world, cancelled,
            )?;
            // Keep authored stroke RGB raw here. The complete layer effect stack
            // is applied to the assembled path frame below, just as it is for fill.
            let stroke_color = style.stroke.color_linear.unwrap_or(color);
            let stroke = crate::gpu_vector::paint_coverage(
                &template,
                &coverage,
                [
                    stroke_color[0] as f32,
                    stroke_color[1] as f32,
                    stroke_color[2] as f32,
                    stroke_color[3] as f32,
                ],
                cancelled,
            )?;
            path_layer = crate::gpu_graph_ops::composite(
                &path_layer,
                &stroke,
                "normal",
                32,
                hdr,
                cancelled,
            )?;
        }
        crate::gpu_compositor::render_source_layer_frame(
            &path_layer,
            crate::gpu_compositor::SourceLayerRenderParams {
                width: doc.composition().width,
                height: doc.composition().height,
                inverse: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                local_size: [
                    doc.composition().width as f64,
                    doc.composition().height as f64,
                ],
                opacity,
                time: effect_time,
                depth,
                hdr,
                cancelled,
            },
        )?
    } else {
        let source = if let Some(child_composition) = nested {
            if !source_time.compare(child_composition.duration).is_lt() {
                return Ok((
                    Some(
                        crate::gpu_compositor::GpuCanvas::new(
                            doc.composition().width,
                            doc.composition().height,
                            effect_time,
                            depth,
                            hdr,
                        )?
                        .finish()?,
                    ),
                    false,
                ));
            }
            if nesting_depth >= 8 {
                return Err(error("LIMIT_EXCEEDED", "composition", "nesting limit"));
            }
            let child=crate::project_color::child_document(doc,&child_composition.id);
            let nested_terminal_eligible = nested_graph_wave_sink_enabled()
                && terminal_canvas.as_deref().is_some_and(|canvas| {
                    let (material_size, _) = evaluate::source_material(doc, layer);
                    let source_time_matches = source_time == effect_time && effect_time == time;
                    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
                    let identity_mapping = world == identity
                        && target_world == scale_world_for_target(identity, target)
                        && target_inverse == scale_inverse_for_target(identity, target);
                    layer.blend == "normal"
                        && opacity == 1.0
                        && material_size
                            == [
                                child_composition.width as f64,
                                child_composition.height as f64,
                            ]
                        && child_composition.width == doc.composition().width
                        && child_composition.height == doc.composition().height
                        && child_composition.width
                            == target.extent[0].saturating_mul(target.divisor)
                        && child_composition.height
                            == target.extent[1].saturating_mul(target.divisor)
                        && output_extent == canvas.extent()
                        && target.extent == canvas.extent()
                        && crate::precision::depth(doc) == 32
                        && crate::precision::depth(&child) == 32
                        && crate::precision::hdr(doc) == crate::precision::hdr(&child)
                        && identity_mapping
                        && source_time_matches
                        && !crate::motion_blur::active(doc)
                        && !crate::motion_blur::active(&child)
                        // The temporal sampler disables the composition-level flag on its clone.
                        // Refuse both an explicitly blurred nested layer and a sampled render-time
                        // override so the graph sink cannot bypass the ordinary temporal path.
                        && !layer.motion_blur
                        && layer.render_time.is_none()
                        && layer.shape.is_none()
                        && layer.masks.iter().all(|mask| !mask.enabled)
                        && layer.effects.iter().all(|effect| !effect.enabled)
                        && !crate::roto::attached(doc, layer)
                });
            if nested_terminal_eligible {
                let child_target =
                    RenderTarget::for_composition(child_composition, target.divisor)?;
                if let Some(canvas) = terminal_canvas.as_deref_mut() {
                    if crate::node_graph::render_gpu_target_into_canvas_cancelable(
                        &child,
                        source_time,
                        nesting_depth + 1,
                        child_target,
                        canvas,
                        &layer.blend,
                        cancelled,
                    )? {
                        return Ok((None, true));
                    }
                }
            }
            std::sync::Arc::new(at_time_gpu_preview_depth_inner_cancelable(
                &child,
                source_time,
                nesting_depth + 1,
                target.divisor,
                cancelled,
            )?)
        } else if let Some(outline)=dynamic_text.as_ref() {
            std::sync::Arc::new(crate::text_animation::resident_outline(outline,source_time,depth,hdr,cancelled)?)
        } else if let Some(path) = outlined_text_path {
            let bytes = read_bounded_outlined_svg(std::path::Path::new(path), &layer.id)?;
            std::sync::Arc::new(crate::gpu_svg::render_outlined_svg(
                &bytes,
                source_time,
                depth,
                hdr,
                cancelled,
            )?)
        } else if let Some(path) = imported_vector_path {
            let (frame, _source_key) = render_vector_source_gpu_cancelable(
                std::path::Path::new(path),
                source_time,
                depth,
                hdr,
                cancelled,
            )?;
            std::sync::Arc::new(frame)
        } else if let Some(path) = native_vector_artwork_path {
            let (frame, _source_key) = render_native_vector_source_gpu_cancelable(
                std::path::Path::new(path),
                source_time,
                depth,
                hdr,
                cancelled,
            )?;
            std::sync::Arc::new(frame)
        } else if let Some(path) = path {
            let path = std::path::Path::new(path);
            if asset.is_some_and(|asset| asset.kind == "video") {
                if crate::footage_time::frame_mix(doc,layer){
                    if asset.is_some_and(|a|crate::video_input_color::explicit(doc,&a.id)){return Err(error("UNSUPPORTED_SOURCE_COLOR",&layer.id,"Frame Mix with explicit raw video interpretation is not yet qualified"));}
                    crate::footage_time::gpu_frame_mix(path,source_time,depth,hdr,cancelled)?
                }else{
                let (decoded,key)=crate::video_input_color::decode_for_item(doc,asset.expect("video source"),source_time,cancelled)?;
                crate::gpu_media::upload_video_frame_cached(
                    &key,
                    &decoded,
                    decoded.display_size[0],
                    decoded.display_size[1],
                    source_time,
                    depth,
                    hdr,
                    cancelled,
                )?
                }
            } else {
                let item = asset.ok_or_else(|| error("INVALID_REFERENCE", &layer.id, "image source item missing"))?;
                let (decoded, key) = crate::source_color::decode_for_item(doc, item, cancelled)?;
                crate::gpu_media::upload_static_legacy_thumbnail_cached(
                    &key,
                    &decoded,
                    source_time,
                    depth,
                    hdr,
                )?
            }
        } else {
            std::sync::Arc::new(crate::gpu_compositor::solid_color_source_frame(
                color,
                opacity,
                source_time,
                depth,
                hdr,
                cancelled,
            )?)
        };
        let solid_shape_fringe = target.divisor > 1
            && solid
            && path.is_none()
            && nested.is_none()
            && vector_geometry.is_none()
            && layer.shape.is_some()
            && asset.is_none_or(|asset| {
                asset.kind == "solid"
                    && asset.path_geometry.is_none()
                    && asset.primitive.is_none()
                    && asset.path.is_none()
            });
        // A feather extends outside the original shape bounds. The flat
        // premultiplied source has to cover that region before the edge mask.
        let feathered_shape = layer.edge_feather > 0.0;
        let source_params = crate::gpu_compositor::SourceLayerRenderParams {
            width: target.extent[0],
            height: target.extent[1],
            inverse: if feathered_shape {
                [1., 0., 0., 1., 0., 0.]
            } else {
                inverse
            },
            local_size: if feathered_shape {
                [doc.composition().width as f64, doc.composition().height as f64]
            } else {
                size
            },
            opacity: if solid { 1.0 } else { opacity },
            time: effect_time,
            depth,
            hdr,
            cancelled,
        };
        let render_source = if direct_target {
            let render_target_source: fn(
                &crate::gpu_frame::GpuFrame,
                [u32; 2],
                [u32; 2],
                crate::gpu_compositor::SourceLayerRenderParams<'_>,
            ) -> Result<crate::gpu_frame::GpuFrame> = if solid_shape_fringe && !feathered_shape {
                crate::gpu_compositor::render_solid_shape_source_layer_frame_on_target
            } else {
                crate::gpu_compositor::render_source_layer_frame_on_target
            };
            render_target_source(
                &source,
                [doc.composition().width, doc.composition().height],
                target.extent,
                source_params,
            )?
        } else {
            crate::gpu_compositor::render_source_layer_frame(
                &source,
                crate::gpu_compositor::SourceLayerRenderParams {
                    width: doc.composition().width,
                    height: doc.composition().height,
                    inverse,
                    local_size: size,
                    opacity: if solid { 1.0 } else { opacity },
                    time: effect_time,
                    depth,
                    hdr,
                    cancelled,
                },
            )?
        };
        render_source
    };
    if !crate::roto::effect_mode(doc) {
        if let Some((record, finish)) =
            crate::roto::layer_matte_frame(doc, layer, effect_time, false)?
        {
            let matte = crate::gpu_roto_matte::load(doc, &record, &finish, cancelled)?;
            frame = crate::gpu_compositor::apply_roto_matte_resident(
                &frame,
                &matte,
                target_inverse,
                size,
                1.0,
                cancelled,
            )?;
        }
    }
    if layer.shape.is_some() || layer.masks.iter().any(|mask| mask.enabled) {
        let mut evaluated_masks = layer
            .tracks
            .iter()
            .any(|track| crate::mask_animation::address(&track.property).is_some())
            .then(|| crate::mask_animation::evaluated_masks(layer, time))
            .transpose()?;
        // Dynamic glyph outlines have a transient cropped origin. Keep mask
        // vertices in the original authored text layer frame while rasterizing
        // against the actual transient glyph bounds (including wider glyphs).
        // A local edit or animation must never mutate the saved mask points.
        if let Some(outline)=dynamic_text.as_ref(){
            let masks=evaluated_masks.get_or_insert_with(||layer.masks.clone());
            for mask in masks {for point in &mut mask.shape.points {point[0]-=outline.offset[0];point[1]-=outline.offset[1];}}
        }
        let masks = evaluated_masks.as_deref().unwrap_or(&layer.masks);
        let entries = crate::mask_animation::render_order(masks)
            .map(|mask| crate::gpu_mask_stack::MaskStackEntry {
                shape: &mask.shape,
                inverted: mask.inverted,
                expansion: if direct_target {mask.expansion*target.pixel_control_scale()} else {mask.expansion},
                feather: if direct_target {mask.feather*target.axis_pixel_control_scale()[0]} else {mask.feather},
                feather_y: if direct_target && target.divisor>1 {
                    // Linked and unlinked feather values are both authored
                    // composition pixels. Explicitly scale each reduced axis
                    // (odd image extents need not share identical spacing).
                    Some(mask.feather_y.unwrap_or(mask.feather)*target.axis_pixel_control_scale()[1])
                } else {mask.feather_y},
                opacity: mask.opacity,
                mode: crate::gpu_mask_stack::MaskCombineMode::from_mask(mask),
            })
            .collect::<Vec<_>>();
        let mask_path_style = vector_geometry
            .map(|_| {
                evaluate::path_style(layer, effect_time)?.ok_or_else(|| {
                    error(
                        "INVALID_DOCUMENT",
                        &layer.id,
                        "path source is missing pathStyle",
                    )
                })
            })
            .transpose()?;
        let mask_position = evaluate::layer_values(layer, effect_time)?.0;
        let mask_local_transform = evaluate::transform(layer, effect_time)?;
        let mut crop = gpu_layer_mask_crop_rect(GpuLayerMaskCropContext {
            geometry: vector_geometry,
            style: mask_path_style.as_ref(),
            size,
            world,
            position: mask_position,
            local_transform: &mask_local_transform,
            // The dynamic text world includes the glyph crop offset even for
            // unparented text. Use it for crop containment, not base position.
            parented: dynamic_text.is_some() || crate::parenting::link(doc, &layer.id).is_some(),
            direct_target,
            target,
            canvas: target.extent,
        })?;
        let shape_feather = if direct_target {
            layer.edge_feather * target.pixel_control_scale()
        } else {
            layer.edge_feather
        };
        if shape_feather > 0.0 {
            // Three box stages at 4x cover at most 1.5 times the
            // requested radius in output pixels.
            let pad = (shape_feather * 1.5).ceil() as u32 + 2;
            crop = [
                crop[0].saturating_sub(pad),
                crop[1].saturating_sub(pad),
                crop[2].saturating_add(pad).min(frame.width()),
                crop[3].saturating_add(pad).min(frame.height()),
            ];
        }
        frame = crate::gpu_mask_stack::apply_ordered_mask_stack_in_crop_with_source_bounds(
            &frame,
            layer.shape.as_ref(),
            size,
            target_world,
            &entries,
            crop,
            shape_feather,
            crate::text_animation::dynamic(layer),
            cancelled,
        )?;
    }
    let mut effects = Vec::new();
    for authored_effect in layer.effects.iter().filter(|effect| effect.enabled) {
        let target_effect =
            if turbulence_domain.is_some() && effect_uses_layer_space(authored_effect) {
                crate::effects::animated(authored_effect, effect_time)
            } else {
                crate::node_graph::scale_effect_to_target(
                    authored_effect.clone(),
                    effect_target,
                    effect_time,
                )
            };
        let effect = &target_effect;
        if effect.kind == "roto_brush" {
            if !effects.is_empty() {
                frame = crate::gpu_effects::apply_chain_frame_with_turbulence_domain(
                    &frame,
                    &effects,
                    hdr,
                    depth as u32,
                    turbulence_domain.as_ref(),
                    cancelled,
                )?
                .0;
                effects.clear();
            }
            if crate::roto::effect_mode(doc) {
                if let Some((record, finish)) =
                    crate::roto::layer_matte_frame(doc, layer, effect_time, false)?
                {
                    let matte = crate::gpu_roto_matte::load(doc, &record, &finish, cancelled)?;
                    let amount = crate::effects::animated(effect, effect_time).amount;
                    frame = crate::gpu_compositor::apply_roto_matte_resident(
                        &frame,
                        &matte,
                        target_inverse,
                        size,
                        amount,
                        cancelled,
                    )?;
                }
            }
        } else if effect.kind==crate::rain_glass::KIND || is_gpu_particle_effect(&effect.kind) {
            if !effects.is_empty() {
                frame = crate::gpu_effects::apply_chain_frame_with_turbulence_domain(
                    &frame,
                    &effects,
                    hdr,
                    depth as u32,
                    turbulence_domain.as_ref(),
                    cancelled,
                )?
                .0;
                effects.clear();
            }
            if effect.kind==crate::rain_glass::KIND{
                frame=crate::rain_glass::render(doc,effect,&frame,time,effect_target,nesting_depth,cancelled)?;
                continue;
            }
            let shader = gpu_particle_shader(&effect.kind)?.ok_or_else(|| {
                error(
                    "GPU_PARTICLE_UNAVAILABLE",
                    &effect.kind,
                    "the required GPU particle implementation is unavailable",
                )
            })?;
            let sprite_inputs = (effect.sprite_source.is_some()
                || effect.curve_emitter.is_some()
                || effect.emitter_source.is_some())
            .then(|| {
                resolve_gpu_particle_sprite_inputs(
                    doc,
                    &layer.id,
                    effect,
                    [frame.width(), frame.height()],
                    frame.time(),
                    nesting_depth,
                    cancelled,
                )
            })
            .transpose()?;
            frame = render_gpu_particle_effect_frame(
                doc,
                effect,
                &frame,
                GpuParticleEffectFrameOptions {
                    shader: &shader.source,
                    supports_pixel_center_clip_v1: shader.supports_pixel_center_clip_v1,
                    resolved_samples: sprite_inputs
                        .as_ref()
                        .map(|inputs| inputs.samples.as_slice()),
                    sprite_atlas: sprite_inputs
                        .as_ref()
                        .and_then(|inputs| inputs.atlas.as_ref()),
                    sprite_frame_indices: sprite_inputs
                        .as_ref()
                        .and_then(|inputs| inputs.frame_indices.as_deref()),
                    sprite_size: sprite_inputs.as_ref().and_then(|inputs| inputs.sprite_size),
                    cancelled,
                },
            )?;
        } else {
            effects.push(effect.clone());
        }
    }
    if !effects.is_empty() {
        if let Some(canvas) = terminal_canvas {
            if turbulence_domain.is_none()
                && frame.width() == output_extent[0]
                && frame.height() == output_extent[1]
                && output_extent == canvas.extent()
                && depth == 32
            {
                canvas.apply_effect_chain(&frame, &effects, &layer.blend, cancelled)?;
                return Ok((None, true));
            }
        }
        frame = crate::gpu_effects::apply_chain_frame_with_turbulence_domain(
            &frame,
            &effects,
            hdr,
            depth as u32,
            turbulence_domain.as_ref(),
            cancelled,
        )?
        .0;
    }
    if frame.width() != output_extent[0] || frame.height() != output_extent[1] {
        frame =
            crate::gpu_resample::resize_box(&frame, output_extent[0], output_extent[1], cancelled)?;
    }
    Ok((Some(frame), false))
}

pub(crate) fn gpu_layer_frame_with_matte_depth(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    nesting_depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<crate::gpu_frame::GpuFrame>> {
    gpu_layer_frame_with_matte_target_depth(
        doc,
        layer,
        time,
        nesting_depth,
        RenderTarget::full(doc.composition()),
        cancelled,
    )
}

pub(crate) fn gpu_layer_frame_with_matte_target_depth_terminal(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    nesting_depth: usize,
    target: RenderTarget,
    canvas: &mut crate::gpu_compositor::GpuCanvas,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Option<crate::gpu_frame::GpuFrame>, bool)> {
    // A track matte is resolved as an ordinary source contribution before it
    // reaches the stack canvas. The terminal route accepts only the direct
    // matte-free layer path; every other case retains the existing GPU route.
    if layer.scene_3d || layer.matte.is_some() {
        return Ok((
            gpu_layer_frame_with_matte_target_depth(
                doc,
                layer,
                time,
                nesting_depth,
                target,
                cancelled,
            )?,
            false,
        ));
    }
    gpu_layer_frame_depth_inner(
        doc,
        layer,
        time,
        nesting_depth,
        target,
        cancelled,
        Some(canvas),
    )
}

pub(crate) fn gpu_layer_frame_with_matte_target_depth(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    nesting_depth: usize,
    target: RenderTarget,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<crate::gpu_frame::GpuFrame>> {
    // Track mattes are nonlinear in the source and matte operands. Render the
    // complete recursive chain in the authored domain, then reduce the final
    // premultiplied result once at the outer preview boundary.
    let render_target = if layer.scene_3d || layer.matte.is_some() {
        RenderTarget::full(doc.composition())
    } else {
        target
    };
    gpu_layer_frame_with_matte_target_depth_inner(
        doc,
        layer,
        time,
        render_target,
        MatteRenderContext {
            depth: nesting_depth,
            chain: 0,
            force_visible: false,
        },
        cancelled,
    )?
    .map(|frame| {
        if render_target.extent == target.extent {
            Ok(frame)
        } else {
            crate::gpu_resample::resize_box(&frame, target.extent[0], target.extent[1], cancelled)
        }
    })
    .transpose()
}

fn gpu_layer_frame_with_matte_target_depth_inner(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    target: RenderTarget,
    context: MatteRenderContext,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<crate::gpu_frame::GpuFrame>> {
    let MatteRenderContext {
        depth: nesting_depth,
        chain: matte_chain,
        force_visible,
    } = context;
    check_cancelled(cancelled)?;
    if layer.kind == "null" || layer.light.is_some() {
        return Ok(Some(
            crate::gpu_compositor::GpuCanvas::new(
                target.extent[0],
                target.extent[1],
                time,
                crate::precision::depth(doc) as u8,
                crate::precision::hdr(doc),
            )?
            .finish()?,
        ));
    }
    if matte_chain >= 8 {
        return Err(error("LIMIT_EXCEEDED", &layer.id, "matte chain limit"));
    }

    let matte = layer.matte.as_ref();
    let mut contribution_layer = layer.clone();
    contribution_layer.matte = None;
    let contribution = if contribution_layer.scene_3d {
        gpu_isolated_scene_matte_source(
            doc,
            &contribution_layer,
            time,
            nesting_depth,
            target,
            force_visible,
            cancelled,
        )?
    } else {
        gpu_layer_frame_depth(
            doc,
            &contribution_layer,
            time,
            nesting_depth,
            target,
            cancelled,
        )?
    };
    let Some(contribution) = contribution else {
        return Ok(None);
    };
    let Some(matte) = matte else {
        return Ok(Some(contribution));
    };
    let matte_layer = doc
        .composition()
        .layers
        .iter()
        .find(|candidate| candidate.id == matte.layer)
        .ok_or_else(|| error("INVALID_REFERENCE", &matte.layer, "matte source is missing"))?;
    let Some(matte_frame) = gpu_layer_frame_with_matte_target_depth_inner(
        doc,
        matte_layer,
        time,
        target,
        MatteRenderContext {
            depth: nesting_depth,
            chain: matte_chain + 1,
            force_visible: true,
        },
        cancelled,
    )?
    else {
        return Ok(None);
    };
    check_cancelled(cancelled)?;
    crate::gpu_graph_ops::matte(
        &contribution,
        &matte_frame,
        &matte.mode,
        crate::precision::depth(doc) as u8,
        crate::precision::hdr(doc),
        cancelled,
    )
    .map(Some)
}

fn gpu_isolated_scene_matte_source(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    nesting_depth: usize,
    target: RenderTarget,
    force_visible: bool,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<crate::gpu_frame::GpuFrame>> {
    let composition = doc.composition();
    if target.authored != [composition.width, composition.height]
        || target.extent[0] == 0
        || target.extent[1] == 0
        || target.extent[0] > composition.width
        || target.extent[1] > composition.height
        || !layer.modifiers.is_empty()
    {
        return Ok(None);
    }
    for effect in layer.effects.iter().filter(|effect| effect.enabled) {
        if effect.kind == "roto_brush" {
            return Ok(None);
        }
        if effect.kind!=crate::rain_glass::KIND && !is_gpu_particle_effect(&effect.kind) && !crate::gpu_effects::is_gpu_effect(&effect.kind)
        {
            return Ok(None);
        }
    }
    check_cancelled(cancelled)?;

    // Match matte_layer_cancelable_with_override: render only the source scene
    // against transparent, retain camera/light siblings, then apply effects and
    // the source's own matte in the recursive caller above.
    let mut isolated = doc.clone();
    let mut source = layer.clone();
    source.matte = None;
    source.blend = "normal".into();
    source.effects.clear();
    if force_visible {
        source.visible = true;
    }
    let source_id = source.id.clone();
    isolated.composition_mut().layer_order = vec![source_id.clone()];
    for candidate in &mut isolated.composition_mut().layers {
        candidate.matte = None;
        candidate.blend = "normal".into();
        if candidate.id == source_id {
            *candidate = source.clone();
        }
    }
    let source = isolated
        .composition()
        .layers
        .iter()
        .find(|candidate| candidate.id == source_id)
        .ok_or_else(|| {
            error(
                "INVALID_REFERENCE",
                &source_id,
                "isolated scene source missing",
            )
        })?;
    let mut frame = crate::scene3d::render_gpu_frame_depth_cancelable(
        &isolated,
        &[source],
        time,
        nesting_depth,
        cancelled,
    )?;
    let effect_time = layer.render_time.unwrap_or(time);
    // GPU effect shaders read the frame timestamp for procedural animation.
    // Keep the matte source at its effective layer time across every batch.
    frame = frame.with_time(effect_time)?;
    let mut effects = Vec::new();
    for authored_effect in layer.effects.iter().filter(|effect| effect.enabled) {
        check_cancelled(cancelled)?;
        // Match the ordinary resident layer route: effects are evaluated in
        // authored order and scaled in the composition's authored domain.
        let effect = crate::node_graph::scale_effect_to_target(
            authored_effect.clone(),
            RenderTarget::full(composition),
            effect_time,
        );
        if effect.kind==crate::rain_glass::KIND || is_gpu_particle_effect(&effect.kind) {
            if !effects.is_empty() {
                frame = crate::gpu_effects::apply_chain_frame(
                    &frame,
                    &effects,
                    crate::precision::hdr(doc),
                    crate::precision::depth(doc),
                    cancelled,
                )?
                .0;
                effects.clear();
            }
            if effect.kind==crate::rain_glass::KIND{
                frame=crate::rain_glass::render(doc,&effect,&frame,time,RenderTarget::full(composition),nesting_depth,cancelled)?;
                continue;
            }
            let shader = gpu_particle_shader(&effect.kind)?.ok_or_else(|| {
                error(
                    "GPU_PARTICLE_UNAVAILABLE",
                    &effect.kind,
                    "the required GPU particle implementation is unavailable",
                )
            })?;
            let sprite_inputs = (effect.sprite_source.is_some()
                || effect.curve_emitter.is_some()
                || effect.emitter_source.is_some())
            .then(|| {
                resolve_gpu_particle_sprite_inputs(
                    doc,
                    &layer.id,
                    &effect,
                    [frame.width(), frame.height()],
                    effect_time,
                    nesting_depth,
                    cancelled,
                )
            })
            .transpose()?;
            let effect_frame = frame.with_time(effect_time)?;
            frame = render_gpu_particle_effect_frame(
                doc,
                &effect,
                &effect_frame,
                GpuParticleEffectFrameOptions {
                    shader: &shader.source,
                    supports_pixel_center_clip_v1: shader.supports_pixel_center_clip_v1,
                    resolved_samples: sprite_inputs
                        .as_ref()
                        .map(|inputs| inputs.samples.as_slice()),
                    sprite_atlas: sprite_inputs
                        .as_ref()
                        .and_then(|inputs| inputs.atlas.as_ref()),
                    sprite_frame_indices: sprite_inputs
                        .as_ref()
                        .and_then(|inputs| inputs.frame_indices.as_deref()),
                    sprite_size: sprite_inputs.as_ref().and_then(|inputs| inputs.sprite_size),
                    cancelled,
                },
            )?
            .with_time(effect_time)?;
        } else {
            effects.push(effect);
        }
    }
    if !effects.is_empty() {
        frame = crate::gpu_effects::apply_chain_frame(
            &frame,
            &effects,
            crate::precision::hdr(doc),
            crate::precision::depth(doc),
            cancelled,
        )?
        .0;
    }
    Ok(Some(frame.with_time(time)?))
}

fn quantize(x: f64) -> u8 {
    (x.clamp(0., 1.) * 255. + 0.5).floor() as u8
}
/// CPU reference pixel conversion. Production outputs should use `gpu_output`.
pub fn rgba8(image: &Image) -> Vec<u8> {
    CPU_RGBA8_PACK_CALLS.fetch_add(1, Ordering::Relaxed);
    let mut bytes = Vec::with_capacity(image.pixels.len() * 4);
    for p in &image.pixels {
        let a = p[3] as f64;
        for premultiplied in &p[..3] {
            let x = if a > 0. {
                (*premultiplied as f64 / a).clamp(0., 1.)
            } else {
                0.
            };
            let encoded = if !image.role.is_color() {
                x
            } else if x <= 0.0031308 {
                12.92 * x
            } else {
                1.055 * x.powf(1. / 2.4) - 0.055
            };
            bytes.push(quantize(encoded));
        }
        bytes.push(quantize(a));
    }
    bytes
}
/// CPU reference PNG encoder. Production outputs should use `gpu_output`.
pub fn png_bytes(image: &Image) -> Result<Vec<u8>> {
    png_bytes_with_origin(image, None)
}
/// CPU reference PNG encoder. Production outputs should use `gpu_output`.
pub fn png_bytes_with_origin(
    image: &Image,
    origin: Option<&crate::provenance::Origin>,
) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        if image.role.is_color() {
            encoder.set_source_srgb(png::SrgbRenderingIntent::RelativeColorimetric);
        }
        crate::export::add_origin(&mut encoder,origin)?;
        let mut writer = encoder
            .write_header()
            .map_err(|e| error("PNG_ERROR", "header", &e.to_string()))?;
        writer
            .write_image_data(&rgba8(image))
            .map_err(|e| error("PNG_ERROR", "pixels", &e.to_string()))?;
        writer
            .finish()
            .map_err(|e| error("PNG_ERROR", "finish", &e.to_string()))?;
    }
    Ok(bytes)
}

fn srgb_linear(byte: u8) -> f64 {
    static TABLE: std::sync::OnceLock<[f64; 256]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        std::array::from_fn(|i| {
            let v = i as f64 / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        })
    })[byte as usize]
}

pub fn inside(shape: &crate::document::Shape, p: [f64; 2]) -> bool {
    let points = &shape.points;
    if shape.kind == "bezier" {
        return inside(&crate::bezier::polygon(shape), p);
    }
    if shape.kind == "polygon" {
        let mut hit = false;
        let mut j = points.len() - 1;
        for i in 0..points.len() {
            let a = points[i];
            let b = points[j];
            if (a[1] > p[1]) != (b[1] > p[1])
                && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
            {
                hit = !hit;
            }
            j = i;
        }
        return hit;
    }
    let a = points[0];
    let b = points[1];
    let min = [a[0].min(b[0]), a[1].min(b[1])];
    let max = [a[0].max(b[0]), a[1].max(b[1])];
    if shape.kind == "ellipse" {
        let rx = (max[0] - min[0]) / 2.;
        let ry = (max[1] - min[1]) / 2.;
        if rx <= 0. || ry <= 0. {
            return false;
        }
        ((p[0] - (min[0] + rx)) / rx).powi(2) + ((p[1] - (min[1] + ry)) / ry).powi(2) <= 1.
    } else {
        p[0] >= min[0] && p[0] < max[0] && p[1] >= min[1] && p[1] < max[1]
    }
}
pub fn coverage(layer: &crate::document::Layer, p: [f64; 2]) -> bool {
    layer.shape.as_ref().is_none_or(|s| inside(s, p))
        && layer
            .masks
            .iter()
            .filter(|m| m.enabled)
            .all(|m| inside(&m.shape, p) != m.inverted)
}

/// Rerasterize a 2D composition into a bounded viewport without modifying its document.
pub fn viewport(
    doc: &Document,
    time: Time,
    origin: [f64; 2],
    scale: f64,
    size: [u32; 2],
) -> Result<Image> {
    viewport_cancelable(doc, time, origin, scale, size, &|| false)
}

pub fn viewport_cancelable(
    doc: &Document,
    time: Time,
    origin: [f64; 2],
    scale: f64,
    size: [u32; 2],
    cancelled: &dyn Fn() -> bool,
) -> Result<Image> {
    check_cancelled(cancelled)?;
    doc.validate()?;
    if !scale.is_finite()
        || scale <= 0.
        || !origin.iter().all(|v| v.is_finite())
        || size.contains(&0)
        || size.iter().any(|v| *v > 4096)
    {
        return Err(error("INVALID_VALUE", "viewport", "Invalid viewport"));
    }
    if crate::modifiers::active(doc) {
        let expanded = crate::modifiers::expand(doc, time)?;
        check_cancelled(cancelled)?;
        return viewport_cancelable(&expanded, time, origin, scale, size, cancelled);
    }
    if composition_requires_authored_mask_sampling(doc) {
        let full=at_time_inner_cancelable(doc,time,0,cancelled)?;
        let mut pixels=Vec::with_capacity(size[0] as usize*size[1] as usize);
        for y in 0..size[1] {
            check_cancelled(cancelled)?;
            for x in 0..size[0] {
                let sx=origin[0]+(x as f64+0.5)/scale;
                let sy=origin[1]+(y as f64+0.5)/scale;
                pixels.push(if sx>=0. && sy>=0. && sx<f64::from(full.width) && sy<f64::from(full.height) {
                    full.pixels[sy.floor() as usize*full.width as usize+sx.floor() as usize]
                } else {[0.;4]});
            }
        }
        return Ok(Image{role:ImageRole::Color,width:size[0],height:size[1],time,pixels});
    }
    let d = viewport_projected_document(doc, origin, scale, size)?;
    at_time_inner_cancelable(&d, time, 0, cancelled)
}

const ORDERED_GPU_BINS_DIAGNOSTIC:&str="org.aetherflow.ordered-gpu-bins-diagnostic";
thread_local! {static ORDERED_GPU_BINS:std::cell::Cell<Option<u32>>=const{std::cell::Cell::new(None)};}
pub(crate) fn ordered_gpu_bins_this_preview()->Option<u32>{ORDERED_GPU_BINS.with(|s|s.get().map(|v|v&0x7fffffff))}
pub(crate) fn gpu_projected_this_preview()->bool{ORDERED_GPU_BINS.with(|s|s.get().is_some_and(|v|v&0x80000000!=0))}
/// Explicit experimental GPU screen-record projection only for eligible
/// true adaptive previews. Manual and Final paths ignore the marker.
pub fn request_gpu_projected_preview(doc:&mut Document){
    request_ordered_gpu_bins_preview(doc,0x80000000);
}
/// Explicit exact CPU-projection oracle for reduced diagnostic comparisons.
pub fn request_cpu_projected_preview(doc:&mut Document){
    request_adaptive_native_viewport(doc);
    doc.extensions.insert(ORDERED_GPU_BINS_DIAGNOSTIC.into(),serde_json::Value::Null);
}
pub(crate) fn with_ordered_gpu_bins<T>(cap:Option<u32>,render:impl FnOnce()->T)->T{
    struct Guard(Option<u32>);
    impl Drop for Guard{fn drop(&mut self){ORDERED_GPU_BINS.with(|s|s.set(self.0));}}
    let _guard=Guard(ORDERED_GPU_BINS.with(|s|s.replace(cap)));
    render()
}
/// Internal diagnostic for real GPU ordered bins in the eligible reduced
/// preview route. Zero selects the automatically bounded tile capacity.
/// Authored/manual/final rendering does not enter this execution scope.
pub fn request_ordered_gpu_bins_preview(doc:&mut Document,cap:u32){
    request_adaptive_native_viewport(doc);
    doc.extensions.insert(ORDERED_GPU_BINS_DIAGNOSTIC.into(),serde_json::json!(cap));
}
const ADAPTIVE_NATIVE_VIEWPORT:&str="org.aetherflow.adaptive-native-viewport";

/// Scoped, explicitly experimental native renderer diagnostic. This is
/// not a project feature, UI option or preference. Final,
/// Full/unsupported paths retain the old renderer.
#[doc(hidden)]
pub fn with_local_instance_projection_diagnostic<T>(f:impl FnOnce()->T)->T {
    crate::gpu_local_raster::diagnostic(true,f)
}
/// Exact existing world-baked raster reference for matched preview tests.
#[doc(hidden)]
pub fn with_legacy_world_projection_diagnostic<T>(f:impl FnOnce()->T)->T{
    crate::gpu_local_raster::diagnostic(false,f)
}
/// Native regression only: force the local producer to refuse, exercise
/// the ordinary default whole-frame legacy GPU retry.
#[doc(hidden)]
pub fn with_local_instance_refusal_diagnostic<T>(f:impl FnOnce()->T)->T{
    crate::gpu_local_raster::refusal_diagnostic(f)
}
/// Mark a disposable renderer work-copy only; ignored by final rendering.
/// Host opt-in on a disposable render copy: reuse a previously qualified
/// background-independent native 3D contribution across 2D compositor edits.
/// Default renders remain unchanged until this route is qualified.
pub fn request_resident_scene_stage_cache(doc:&mut Document){crate::scene_stage_cache::request(doc);}
/// Host preview enrollment only, after the UI selects parked full shaded
/// Composition quality. The worker still certifies exact reachable sources
/// and falls back to its ordinary native renderer when uncertain.
pub fn configure_resident_scene_stage_preview(doc:&mut Document,enabled:bool)->bool{
    crate::scene_stage_cache::configure_preview_request(doc,enabled)
}


pub fn request_adaptive_native_viewport(doc:&mut Document) {
    let composition=doc.composition().id.clone();
    doc.extensions.insert(ADAPTIVE_NATIVE_VIEWPORT.into(),serde_json::Value::String(composition));
}

/// Conservative admission for a true reduced 3D raster. Canvas-wide
/// adjustments, feather, motion blur, active graph/modifier and specialized
/// atmosphere/refractive effect routes still require their established
/// full-render fallback. Ordinary 2D layer transforms, alpha and layer
/// effects are evaluated by the native projected viewport renderer.
/// Spatial mask controls are authored composition pixels, not viewport pixels.
/// A viewport projection changes the raster domain without changing these
/// values. Use the authored frame for filtered masks (including animated
/// controls and nested compositions), rather than making feather narrow when
/// an idle, zoomed detail view is drawn over the playback frame.
fn layer_has_authored_mask_filter(layer: &crate::document::Layer) -> bool {
    layer.masks.iter().filter(|m|m.enabled).any(|mask| {
        mask.feather_axes().iter().any(|v|*v!=0.) || mask.expansion!=0.
            || mask.id.as_deref().is_some_and(|id|layer.tracks.iter().any(|track|
                matches!(crate::mask_animation::address(&track.property),
                    Some((target,"feather"|"featherY"|"expansion")) if target==id)))
    })
}
pub fn composition_requires_authored_mask_sampling(doc:&Document)->bool {
    if crate::render_3d_image::has_binding(doc){return true;}
    // A composition graph can use contributions from outside its canonical
    // layer stack. Be conservative there, without penalizing ordinary
    // compositions merely because an unrelated project item has a mask.
    if crate::node_graph::active(doc) {
        return doc.compositions.iter().any(|comp|comp.layers.iter().any(layer_has_authored_mask_filter));
    }
    let mut visited=std::collections::BTreeSet::new();
    let mut pending=vec![doc.composition().id.as_str()];
    while let Some(id)=pending.pop() {
        if !visited.insert(id){continue;}
        let Some(comp)=doc.compositions.iter().find(|c|c.id==id) else {continue;};
        if comp.layers.iter().any(layer_has_authored_mask_filter){return true;}
        if crate::node_graph::get_for_composition(doc,id).is_some_and(|g|g.enabled)
            && doc.compositions.iter().any(|c|c.layers.iter().any(layer_has_authored_mask_filter)) {
            return true;
        }
        pending.extend(comp.layers.iter().filter_map(|l|l.source.as_deref()).filter(|source|
            doc.compositions.iter().any(|c|c.id==*source)));
    }
    false
}
// Keep the adjustment in the ordered layer stack: a no-op adjustment may
// still delimit shared 3D groups. Only its actual pass is mathematically inert.
// A zero opacity without any authored opacity-changing channel is static;
// conservatively retain the full-size fallback for all animated variants.
fn adaptive_adjustment_is_noop(layer:&crate::document::Layer)->bool {
    layer.kind=="adjustment" && (!layer.effects.iter().any(|effect|effect.enabled)
        || (layer.opacity<=0. && !layer.tracks.iter().any(|track|track.property=="opacity")
            && !layer.expressions.contains_key("opacity") && layer.animation_nodes.is_empty()))
}
pub fn adaptive_native_3d_supported(doc:&Document)->bool {
    let layers=&doc.composition().layers;
    layers.iter().any(|l|l.visible && l.scene_3d && l.camera.is_none() && l.light.is_none() && (l.kind!="null" || crate::mograph3d::generator(l)))
        && !crate::motion_blur::active(doc) && !crate::node_graph::active(doc) && !crate::modifiers::active(doc)
        && !composition_requires_authored_mask_sampling(doc)
        && !layers.iter().any(|l|l.visible && ((l.kind=="adjustment" && !adaptive_adjustment_is_noop(l)) || l.edge_feather>0.
            || l.effects.iter().any(|e|e.enabled && matches!(e.kind.as_str(),"particles3d"|"density3d"|"density_instance"|"rain_glass"))))
}

/// GPU renderer counterpart to [`viewport_cancelable`]. Unfiltered geometry
/// is projected into the requested viewport pixel grid. Authored-pixel mask
/// filters, adjustment layers and shape feather instead preserve the
/// authored GPU frame and sample that frame into the viewport.
pub fn viewport_gpu_cancelable(
    doc: &Document,
    time: Time,
    origin: [f64; 2],
    scale: f64,
    size: [u32; 2],
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    check_cancelled(cancelled)?;
    // Direct viewport workers otherwise bypass the ordinary Preview wrapper.
    let _frame_admission=crate::native_render_admission::enter(doc,cancelled)?;
    doc.validate()?;
    validate_viewport(origin, scale, size)?;
    if crate::project_color::active(doc){
        let frame=crate::project_color::render_gpu(doc,time,0,cancelled)?;
        let mut canvas=crate::gpu_compositor::GpuCanvas::new(size[0],size[1],time,32,true)?;
        canvas.blend_affine_frame(&frame,[1./scale,0.,0.,1./scale,origin[0],origin[1]],
            [f64::from(frame.width()),f64::from(frame.height())],1.,"normal",cancelled)?;
        return canvas.finish();
    }
    if crate::modifiers::active(doc) {
        let expanded = crate::modifiers::expand(doc, time)?;
        check_cancelled(cancelled)?;
        return viewport_gpu_cancelable(&expanded, time, origin, scale, size, cancelled);
    }
    if composition_requires_authored_mask_sampling(doc) || doc
        .composition()
        .layers
        .iter()
        .any(|layer| layer.kind == "adjustment" || layer.edge_feather > 0.0)
    {
        let full = at_time_gpu_depth_cancelable(doc, time, 0, cancelled)?;
        let mut canvas = crate::gpu_compositor::GpuCanvas::new(
            size[0],
            size[1],
            time,
            full.depth(),
            full.hdr(),
        )?;
        canvas.blend_affine_frame(
            &full,
            [1. / scale, 0., 0., 1. / scale, origin[0], origin[1]],
            [f64::from(full.width()), f64::from(full.height())],
            1.,
            "normal",
            cancelled,
        )?;
        return canvas.finish();
    }
    let projected = viewport_projected_document(doc, origin, scale, size)?;
    at_time_gpu_depth_cancelable(&projected, time, 0, cancelled)
}

fn viewport_projected_document(
    doc: &Document,
    origin: [f64; 2],
    scale: f64,
    size: [u32; 2],
) -> Result<Document> {
    validate_viewport(origin, scale, size)?;
    let mut projected = doc.clone();
    projected.extensions.insert(
        "org.aetherflow.viewport-projection".into(),
        serde_json::json!({
            "composition": doc.composition().id,
            "view": [
                origin[0], origin[1], scale,
                doc.composition().width as f64,
                doc.composition().height as f64
            ]
        }),
    );
    let transform = [
        scale,
        0.0,
        0.0,
        scale,
        -origin[0] * scale,
        -origin[1] * scale,
    ];
    let mut links = projected
        .extensions
        .get(crate::parenting::EXT)
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    for layer in &doc.composition().layers {
        let old = crate::parenting::link(doc, &layer.id).unwrap_or(crate::parenting::Link {
            parent: None,
            offset: crate::parenting::IDENTITY,
        });
        if old.parent.is_none() && !layer.scene_3d {
            links[&layer.id] = serde_json::to_value(crate::parenting::Link {
                parent: None,
                offset: crate::parenting::multiply(transform, old.offset),
            })
            .map_err(|failure| error("DOCUMENT_ERROR", "viewport", &failure.to_string()))?;
        }
    }
    projected
        .extensions
        .insert(crate::parenting::EXT.into(), links);
    crate::editor::feature(&mut projected, "layer-parenting.v1");
    projected.composition_mut().width = size[0];
    projected.composition_mut().height = size[1];
    projected.validate()?;
    Ok(projected)
}

fn validate_viewport(origin: [f64; 2], scale: f64, size: [u32; 2]) -> Result<()> {
    if !scale.is_finite()
        || scale <= 0.0
        || !origin.iter().all(|value| value.is_finite())
        || size.contains(&0)
        || size.iter().any(|value| *value > 4096)
    {
        return Err(error("INVALID_VALUE", "viewport", "Invalid viewport"));
    }
    Ok(())
}

/// Selected layer input with its explicitly provided prefix effect stack.
pub fn effect_input(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    depth: usize,
) -> Result<Image> {
    effect_input_cancelable(doc, layer, time, depth, &|| false)
}

/// Cancelable render of a layer immediately before one selected effect. The
/// supplied layer must contain only the effect prefix being inspected.
pub fn effect_input_cancelable(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Image> {
    check_cancelled(cancelled)?;
    let mut isolated = doc.clone();
    for l in &mut isolated.composition_mut().layers {
        if l.id != layer.id {
            l.effects.clear();
        }
    }
    crate::node_graph::store(&mut isolated, &crate::node_graph::Graph::default());
    isolated.composition_mut().motion_blur.enabled = false;
    matte_layer_cancelable(&isolated, layer, time, depth, 0, true, cancelled)
}

/// Resident GPU render immediately before the supplied layer effect prefix.
/// Unsupported layer/source families return an explicit GPU error; callers
/// must not silently materialize a CPU image for normal preview work.
pub fn effect_input_gpu_cancelable(
    doc: &Document,
    layer: &crate::document::Layer,
    time: Time,
    depth: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<crate::gpu_frame::GpuFrame> {
    check_cancelled(cancelled)?;
    let mut isolated = doc.clone();
    for candidate in &mut isolated.composition_mut().layers {
        if candidate.id != layer.id {
            candidate.effects.clear();
        }
    }
    crate::node_graph::store(&mut isolated, &crate::node_graph::Graph::default());
    isolated.composition_mut().motion_blur.enabled = false;
    gpu_layer_frame_depth(
        &isolated,
        layer,
        time,
        depth,
        RenderTarget::full(isolated.composition()),
        cancelled,
    )?
    .ok_or_else(|| {
        error(
            "GPU_UNSUPPORTED",
            &layer.id,
            "effect input source or prefix has no resident GPU stage",
        )
    })
}

/// Disposable projection metadata for a zoomed viewer; never changes the authored camera.
pub(crate) fn viewport_projection(doc: &Document) -> Option<[f64; 5]> {
    let v = doc.extensions.get("org.aetherflow.viewport-projection")?;
    if v.get("composition")?.as_str()? != doc.composition().id {
        return None;
    }
    serde_json::from_value(v.get("view")?.clone()).ok()
}

#[cfg(test)]
mod particle_precomp_sprite_tests {
    use super::*;
    use crate::document::{ParticlePrecompFrameMode as Mode, ParticleSpriteSource};
    use crate::particle_core::ParticleSample;

    fn sample(ordinal: u32, birth_time: Time, age_seconds: f64) -> ParticleSample {
        ParticleSample {
            id: crate::particle_core::ParticleId {
                seed: 1,
                emitter_id: 7,
                event_kind: 1,
                event_id: 1,
                ordinal,
            },
            birth_time,
            age_seconds,
            normalized_age: (age_seconds / 10.0).clamp(0.0, 1.0),
            position: [1.0, 1.0],
        }
    }

    fn doc_and_effect(duration: Time, burst_count: f64) -> (Document, crate::document::Effect) {
        let mut doc = crate::editor::blank();
        doc.composition_mut().width = 4;
        doc.composition_mut().height = 4;
        doc.composition_mut().duration = duration;
        let mut source = doc.composition().clone();
        source.id = "sprite-comp".into();
        source.name = "Sprite source".into();
        source.layers[0].id = "sprite-comp-layer".into();
        source.layer_order = vec!["sprite-comp-layer".into()];
        source.layers[0].color_linear = [0.0, 1.0, 0.0, 1.0];
        doc.compositions.push(source);
        let mut effect = crate::effects::default_effect("particles");
        effect.params.extend(
            [
                ("particle_system_version", 1.0),
                ("emission_mode", 1.0),
                ("burst_count", burst_count),
                ("burst_time", 0.0),
                ("lifetime", 4.0),
                ("velocity_x", 0.0),
                ("velocity_y", 0.0),
            ]
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value)),
        );
        effect.sprite_source = Some(ParticleSpriteSource::Precomp {
            composition_id: "sprite-comp".into(),
            frame_mode: Mode::Fixed { frame: 0 },
            start_frame: None,
            end_frame_exclusive: None,
        });
        (doc, effect)
    }

    #[test]
    fn frame_modes_are_stable_and_age_selection_uses_exact_rational_time() {
        let fps = Time::new(24_000, 1_001).unwrap();
        let start = 10;
        let end = 14;
        let birth = Time::new(1_001, 48_000).unwrap();
        let exact_two_frames = Time::new(5_005, 48_000).unwrap();
        let before_two_frames = Time::new(5_004, 48_000).unwrap();
        let first = sample(0, birth, 0.0);
        let aged_first = sample(0, birth, 2.75);
        assert_eq!(
            particle_sprite_frame_for_sample(
                Mode::SequentialPerBirth,
                &aged_first,
                start,
                end,
                fps,
                exact_two_frames,
            )
            .unwrap(),
            start
        );
        assert_eq!(
            particle_sprite_frame_for_sample(
                Mode::SequentialPerBirth,
                &sample(1, birth, 0.0),
                start,
                end,
                fps,
                exact_two_frames,
            )
            .unwrap(),
            start + 1
        );
        assert_eq!(
            particle_sprite_frame_for_sample(
                Mode::AgeRelativeLoop,
                &first,
                start,
                end,
                fps,
                exact_two_frames,
            )
            .unwrap(),
            start + 2
        );
        assert_eq!(
            particle_sprite_frame_for_sample(
                Mode::AgeRelativeLoop,
                &first,
                start,
                end,
                fps,
                before_two_frames,
            )
            .unwrap(),
            start + 1
        );
        assert_eq!(
            particle_sprite_frame_for_sample(
                Mode::AgeRelativeHold,
                &sample(0, Time::new(0, 1).unwrap(), 100.0),
                start,
                end,
                fps,
                Time::new(100, 1).unwrap(),
            )
            .unwrap(),
            end - 1
        );
        let random_a = particle_sprite_frame_for_sample(
            Mode::RandomPerParticle,
            &first,
            start,
            end,
            fps,
            Time::new(2, 1).unwrap(),
        )
        .unwrap();
        let random_b = particle_sprite_frame_for_sample(
            Mode::RandomPerParticle,
            &sample(0, birth, 3.5),
            start,
            end,
            fps,
            Time::new(99, 1).unwrap(),
        )
        .unwrap();
        assert_eq!(
            random_a, random_b,
            "random choice stays fixed for the birth ID"
        );

        // Baked playback retains particle IDs and birth times. Sprite choices
        // therefore match live playback even when the current age differs.
        let live = sample(3, birth, 0.25);
        let baked = sample(3, birth, 1.75);
        for mode in [
            Mode::RandomPerParticle,
            Mode::SequentialPerBirth,
            Mode::AgeRelativeLoop,
            Mode::AgeRelativeHold,
        ] {
            assert_eq!(
                particle_sprite_frame_for_sample(mode, &live, start, end, fps, exact_two_frames,)
                    .unwrap(),
                particle_sprite_frame_for_sample(mode, &baked, start, end, fps, exact_two_frames,)
                    .unwrap(),
                "baked/live frame choice should agree for {mode:?}"
            );
        }
    }

    #[test]
    fn precomp_atlas_allows_fixed_long_source_and_rejects_only_oversized_selected_set() {
        let (doc, effect) = doc_and_effect(Time::new(50, 1).unwrap(), 3.0);
        let source = &doc.compositions[1];
        let atlas = resolve_particle_sprite_atlas(
            ParticleSpriteAtlasRequest {
                doc: &doc,
                target_layer_id: "particle-layer",
                effect: &effect,
                source,
                mode: Mode::Fixed { frame: 999 },
                start_frame: None,
                end_frame_exclusive: None,
                render_size: [4, 4],
                time: Time::new(0, 1).unwrap(),
                depth: 0,
            },
            &|| false,
        )
        .unwrap();
        assert_eq!(atlas.frames.len(), 1);
        assert_eq!(atlas.particle_frame_indices, vec![0, 0, 0]);

        let (doc, mut effect) = doc_and_effect(Time::new(10, 1).unwrap(), 65.0);
        let source = &doc.compositions[1];
        let error = resolve_particle_sprite_atlas(
            ParticleSpriteAtlasRequest {
                doc: &doc,
                target_layer_id: "particle-layer",
                effect: &effect,
                source,
                mode: Mode::SequentialPerBirth,
                start_frame: Some(0),
                end_frame_exclusive: Some(100),
                render_size: [4, 4],
                time: Time::new(0, 1).unwrap(),
                depth: 0,
            },
            &|| false,
        )
        .unwrap_err();
        assert_eq!(error.code, "LIMIT_EXCEEDED");
        effect.params.insert("burst_count".into(), 0.0);
        let empty = resolve_particle_sprite_atlas(
            ParticleSpriteAtlasRequest {
                doc: &doc,
                target_layer_id: "particle-layer",
                effect: &effect,
                source,
                mode: Mode::SequentialPerBirth,
                start_frame: Some(0),
                end_frame_exclusive: Some(100),
                render_size: [4, 4],
                time: Time::new(0, 1).unwrap(),
                depth: 0,
            },
            &|| false,
        )
        .unwrap();
        assert!(empty.frames.is_empty());
        assert!(empty.particle_positions.is_empty());
    }
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;

    #[test]
    #[ignore = "requires a native GPU; invoked by GPU validation"]
    fn gpu_nested_composition_uses_child_source_clock_and_parent_layer_clock() {
        let mut doc = crate::editor::blank();
        {
            let parent = doc.composition_mut();
            parent.width = 8;
            parent.height = 8;
            parent.fps = Time::new(24, 1).unwrap();
            for layer in &mut parent.layers {
                layer.visible = false;
            }
        }
        let mut child = doc.composition().clone();
        child.id = "gpu-child-clock".into();
        child.name = "GPU child clock".into();
        child.width = 8;
        child.height = 8;
        child.fps = Time::new(30, 1).unwrap();
        child.duration = Time::new(2, 1).unwrap();
        child.layer_order = vec!["gpu-child-layer".into()];
        child.layers.truncate(1);
        child.layers[0].id = "gpu-child-layer".into();
        child.layers[0].visible = true;
        child.layers[0].size = [8.0, 8.0];
        child.layers[0].position = [0.0, 0.0];
        child.layers[0].color_linear = [1.0, 0.0, 0.0, 1.0];
        child.layers[0].opacity = 1.0;
        child.layers[0].tracks = vec![crate::document::Track {
            property: "opacity".into(),
            interpolation: "linear".into(),
            keys: vec![
                crate::document::Key {
                    time: Time::new(0, 1).unwrap(),
                    value: serde_json::json!(0.0),
                    tangents: None,
                },
                crate::document::Key {
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(1.0),
                    tangents: None,
                },
            ],
        }];
        doc.compositions.push(child);
        crate::editor::feature(&mut doc, "composition-instances.v1");
        let (_, crate::session::Command::ReplaceDocument { document }) =
            crate::editor::instance_at(&doc, "gpu-child-clock", 24).unwrap()
        else {
            unreachable!()
        };
        doc = document;
        let parent_duration = doc.composition().duration;
        let instance = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.source.as_deref() == Some("gpu-child-clock"))
            .unwrap();
        instance.timing.as_mut().unwrap().out_point = parent_duration;
        instance.tracks.push(crate::document::Track {
            property: "opacity".into(),
            interpolation: "linear".into(),
            keys: vec![
                crate::document::Key {
                    time: Time::new(1, 1).unwrap(),
                    value: serde_json::json!(1.0),
                    tangents: None,
                },
                crate::document::Key {
                    time: Time::new(2, 1).unwrap(),
                    value: serde_json::json!(0.0),
                    tangents: None,
                },
                crate::document::Key {
                    time: Time::new(3, 1).unwrap(),
                    value: serde_json::json!(1.0),
                    tangents: None,
                },
            ],
        });
        doc.validate().unwrap();

        let parent_time = Time::new(3, 2).unwrap();
        let cpu = at_time(&doc, parent_time).unwrap();
        let gpu = at_time_gpu_cancelable(&doc, parent_time, &|| false)
            .unwrap()
            .readback_image()
            .unwrap();
        assert_eq!((gpu.width, gpu.height, gpu.time), (8, 8, parent_time));
        let center = 3 * gpu.width as usize + 3;
        assert!((cpu.pixels[center][3] - 0.25).abs() < 1.0e-6);
        for channel in 0..4 {
            assert!(
                (gpu.pixels[center][channel] - cpu.pixels[center][channel]).abs() < 2.0e-5,
                "center channel {channel}: GPU {} != CPU {}",
                gpu.pixels[center][channel],
                cpu.pixels[center][channel]
            );
        }

        for boundary_time in [Time::new(1, 2).unwrap(), Time::new(3, 1).unwrap()] {
            let cpu = at_time(&doc, boundary_time).unwrap();
            let gpu = at_time_gpu_cancelable(&doc, boundary_time, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
            assert_eq!(gpu.time, boundary_time);
            assert!(cpu.pixels.iter().all(|pixel| pixel[3] == 0.0));
            assert!(gpu.pixels.iter().all(|pixel| pixel[3] == 0.0));
        }
    }

    #[test]
    #[ignore = "requires a native GPU; invoked by GPU validation"]
    fn gpu_raster_without_effects_matches_cpu_layer_sampling() {
        static NEXT_TEMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let (path, file) = loop {
            let index = NEXT_TEMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "aetherflow-render-gpu-raster-{}-{index}.png",
                std::process::id()
            ));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(file) => break (path, file),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create temporary raster: {error}"),
            }
        };
        drop(file);
        struct DropFile(std::path::PathBuf);
        impl Drop for DropFile {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let _cleanup = DropFile(path.clone());
        image::RgbaImage::from_raw(
            3,
            2,
            vec![
                255, 0, 0, 255, 0, 255, 0, 192, 0, 0, 255, 128, 40, 80, 120, 64, 200, 120, 20, 255,
                100, 60, 220, 160,
            ],
        )
        .unwrap()
        .save(&path)
        .unwrap();

        let mut doc = crate::editor::blank();
        doc.composition_mut().width = 9;
        doc.composition_mut().height = 7;
        let layer_id = doc.composition().layers[0].id.clone();
        doc.assets.push(crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.to_string_lossy().into_owned()),
            duration: None,
            id: "ordinary-raster".into(),
            name: "Ordinary raster fixture".into(),
            kind: "image".into(),
            size: [3.0, 2.0],
            color_linear: [1.0; 4],
        });
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        layer.source = Some("ordinary-raster".into());
        layer.size = [4.5, 3.0];
        layer.position = [2.25, 1.75];
        layer.opacity = 0.72;
        layer.transform = crate::document::Transform {
            rotation: 23.0,
            scale: [1.25, 0.8],
            anchor: [0.75, 0.5],
        };
        crate::editor::feature(&mut doc, "project-items.v1");
        crate::editor::feature(&mut doc, "media-sources.v1");
        crate::editor::feature(&mut doc, "transform-2d.v1");
        doc.validate().unwrap();

        let time = Time::new(7, 24).unwrap();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let frame = gpu_layer_frame(&doc, layer, time, &|| false)
            .unwrap()
            .expect("ordinary file raster should use the resident source path");
        let expected = matte_layer_cancelable(&doc, layer, time, 0, 0, true, &|| false).unwrap();
        let actual = frame.readback_image().unwrap();
        assert_eq!((actual.width, actual.height, actual.time), (9, 7, time));
        for (index, (actual, expected)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 2.0e-4,
                    "pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
    }

    #[test]
    #[ignore = "requires a native GPU and system font; invoked by GPU validation"]
    fn gpu_generated_outlined_text_layer_and_particle_sprite_stay_resident() {
        static NEXT_TEMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let index = NEXT_TEMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "aetherflow-gpu-outlined-text-{}-{index}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).unwrap();
        struct DropDirectory(std::path::PathBuf);
        impl Drop for DropDirectory {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = DropDirectory(directory.clone());

        let text = crate::text::TextSource {
            content: "GPU text".into(),
            size: 18.0,
            color: [220, 90, 30, 211],
            stroke_width: 0.75,
            stroke: [20, 40, 80, 173],
            ..crate::text::TextSource::default()
        };
        let svg = crate::text::outlined_text(&text, 128, 48).unwrap();
        let path = directory.join("outlined.svg");
        std::fs::write(&path, svg).unwrap();
        let mut item = crate::media::import(&path, &directory, "generated-text".into()).unwrap();
        item.kind = "text".into();

        let mut doc = crate::editor::blank();
        doc.composition_mut().width = 128;
        doc.composition_mut().height = 48;
        let layer_id = doc.composition().layers[0].id.clone();
        doc.assets.push(item);
        doc.composition_mut().layers[0].source = Some("generated-text".into());
        doc.composition_mut().layers[0].size = [128.0, 48.0];
        crate::editor::feature(&mut doc, "project-items.v1");
        crate::editor::feature(&mut doc, "media-sources.v1");
        crate::editor::feature(&mut doc, "live-text.v1");
        doc.extensions.insert(
            crate::text::EXT.into(),
            serde_json::json!({"generated-text": text}),
        );
        doc.validate().unwrap();
        let doc = serde_json::from_slice::<Document>(&serde_json::to_vec(&doc).unwrap()).unwrap();

        let time = Time::new(3, 24).unwrap();
        reset_cpu_pixel_path_counters();
        let frame = at_time_gpu_cancelable(&doc, time, &|| false).unwrap();
        assert_eq!(
            (frame.width(), frame.height(), frame.time()),
            (128, 48, time)
        );
        assert_eq!(frame.depth(), 32);
        assert!(!frame.hdr());
        let actual = frame.readback_image().unwrap();
        assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
        assert_eq!(
            cpu_pixel_path_counters(),
            CpuPixelPathCounters::default(),
            "resident text render must not enter a CPU pixel path"
        );

        let mut effect = crate::effects::default_effect("particles");
        effect.params.insert("burst_count".into(), 1.0);
        effect.params.insert("burst_time".into(), 0.0);
        effect.params.insert("lifetime".into(), 2.0);
        effect.sprite_source = Some(crate::document::ParticleSpriteSource::Image {
            asset_id: "generated-text".into(),
        });
        reset_cpu_pixel_path_counters();
        let inputs = resolve_gpu_particle_sprite_inputs(
            &doc,
            &layer_id,
            &effect,
            [128, 48],
            time,
            0,
            &|| false,
        )
        .unwrap();
        let atlas = inputs
            .atlas
            .expect("outlined text sprite should be resident");
        assert_eq!(atlas.layers, 1);
        let indices = inputs
            .frame_indices
            .as_ref()
            .expect("single text sprite frame");
        assert_eq!(indices.len(), inputs.samples.len());
        assert!(indices.iter().all(|index| *index == 0));
        assert_eq!(inputs.sprite_size, Some([atlas.width, atlas.height]));
        assert_eq!(
            cpu_pixel_path_counters(),
            CpuPixelPathCounters::default(),
            "text particle source must not materialize CPU pixels"
        );
    }

    #[test]
    #[ignore = "requires a native GPU"]
    fn gpu_shape_edge_feather_crosses_the_native_shape_boundary() {
        let mut doc = crate::editor::blank();
        crate::editor::feature(&mut doc, "shape-masks.v1");
        let comp = doc.composition_mut();
        comp.width = 84;
        comp.height = 64;
        let layer = &mut comp.layers[0];
        layer.position = [20., 14.];
        layer.size = [40., 36.];
        layer.color_linear = [0.6, 0.25, 0.1, 1.0];
        layer.shape = Some(crate::document::Shape {
            kind: "ellipse".into(),
            points: vec![[0., 0.], [40., 36.]],
        });
        let id = layer.id.clone();
        let mut session = crate::session::Session::new(doc).unwrap();
        let time = Time::new(0, 1).unwrap();
        let render = |d: &Document| {
            at_time_gpu_cancelable(d, time, &|| false)
                .unwrap().readback_image().unwrap()
        };
        let hard = render(session.document());
        let command = |amount| crate::session::Command::Property {
            layer: id.clone(),
            property: "edgeFeather".into(),
            value: serde_json::json!(amount),
        };
        for invalid in [-1., 501.] {
            assert!(session.apply(session.revision(), &[command(invalid)]).is_err());
        }
        session.apply(session.revision(), &[command(8.)]).unwrap();
        let doc = session.document();
        assert_eq!(doc.composition().layers[0].edge_feather, 8.);
        assert!(doc.required_features.iter().any(|f| f == "shape-edge-feather.v1"));
        assert_eq!(at_time(doc, time).unwrap_err().code, "GPU_REQUIRED");
        let soft = render(doc);
        let pixel = |im: &Image, x: usize, y: usize| im.pixels[y * 84 + x];
        assert!(pixel(&hard, 19, 31)[3] < 0.001);
        let hard_values = [16, 18, 19, 20, 21, 23].map(|x| pixel(&hard, x, 31)[3]);
        assert!(hard_values[5] > 0.98, "hard: {hard_values:?}");
        let values = [16, 18, 19, 20, 21, 23].map(|x| pixel(&soft, x, 31)[3]);
        assert!(values.windows(2).all(|pair| pair[0] < pair[1]), "{values:?}");
        assert!(values[2] > 0.15 && values[3] < 0.85, "hard: {hard_values:?}, soft: {values:?}");
        assert!(pixel(&soft, 40, 31)[3] > 0.999);
        assert!(pixel(&soft, 5, 31)[3] < 0.001);
        let p = pixel(&soft, 19, 31);
        assert!((p[0] / p[3] - 0.6).abs() < 0.003);
        assert!(serde_json::from_slice::<Document>(&doc.serialize().unwrap()).unwrap()
            .validate().is_ok());
    }

    #[test]
    #[ignore = "requires a native GPU"]
    fn gpu_shape_edge_feather_keeps_authored_width_across_quality_and_zoom() {
        let mut doc = crate::editor::blank();
        let comp = doc.composition_mut();
        comp.width = 193;
        comp.height = 147;
        let layer = &mut comp.layers[0];
        layer.position = [51., 18.];
        layer.size = [68., 90.];
        layer.color_linear = [0.6, 0.25, 0.1, 1.0];
        layer.shape = Some(crate::document::Shape {
            kind: "rectangle".into(),
            points: vec![[0., 0.], [68., 90.]],
        });
        layer.edge_feather = 24.;
        crate::editor::feature(&mut doc, "shape-masks.v1");
        crate::editor::feature(&mut doc, "shape-edge-feather.v1");
        let mut native = doc.clone();
        crate::editor::materialize_sources(&mut native).unwrap();
        let time = Time::new(0, 1).unwrap();
        let alpha = |im: &Image, x: usize, y: usize| {
            im.pixels[y * im.width as usize + x][3]
        };
        let full = at_time_gpu_cancelable(&native, time, &|| false).unwrap();
        let sample = |image: &Image| {
            (9..18).map(|x| alpha(image, x, 16)).collect::<Vec<_>>()
        };
        let quarter = at_time_gpu_preview_cancelable(&native, time, 4, &|| false).unwrap();
        let reference = crate::gpu_resample::resize_box(
            &full, quarter.width(), quarter.height(), &|| false
        ).unwrap().readback_image().unwrap();
        let reference = sample(&reference);
        let actual = sample(&quarter.readback_image().unwrap());
        let errors = reference.iter().zip(actual.iter()).map(|(a,b)| (a-b).abs());
        assert!(errors.fold(0.0_f32, f32::max) <= 0.04, "Full downsampled: {reference:?}; Quarter: {actual:?}");
        let viewport = viewport_gpu_cancelable(
            &native, time, [0., 0.], 2., [386, 294], &|| false
        ).unwrap().readback_image().unwrap();
        let full = full.readback_image().unwrap();
        let authored = alpha(&full, 39, 62);
        assert!(authored > 0.05 && authored < 0.3, "{authored}");
        let zoomed = alpha(&viewport, 79, 125);
        assert!((authored-zoomed).abs() <= 0.03, "{authored} vs {zoomed}");
    }

    #[test]
    #[ignore = "requires a native GPU; invoked by GPU validation"]
    fn gpu_layer_mask_stack_matches_cpu_sampling() {
        let mut doc = crate::editor::blank();
        crate::editor::feature(&mut doc, "shape-masks.v1");
        doc.composition_mut().width = 18;
        doc.composition_mut().height = 14;
        let layer_id = doc.composition().layers[0].id.clone();
        let layer = &mut doc.composition_mut().layers[0];
        layer.size = [12.0, 10.0];
        layer.position = [2.0, 1.0];
        layer.masks = vec![crate::document::Mask {
            id: None,
            name: None,
            shape: crate::document::Shape {
                kind: "ellipse".into(),
                points: vec![[1.0, 1.0], [11.0, 9.0]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 0.75,
            feather: 0.5,
            feather_y: None,
            expansion: 0.5,
        }];
        doc.validate().unwrap();
        let time = Time::new(1, 2).unwrap();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|candidate| candidate.id == layer_id)
            .unwrap();
        let actual = gpu_layer_frame(&doc, layer, time, &|| false)
            .unwrap()
            .expect("legacy mask stacks have a resident GPU path")
            .readback_image()
            .unwrap();
        let expected = matte_layer_cancelable(&doc, layer, time, 0, 0, true, &|| false).unwrap();
        assert_eq!((actual.width, actual.height, actual.time), (18, 14, time));
        for (index, (actual, expected)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 3.0e-3,
                    "pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
    }

    #[test]
    #[ignore = "requires a native GPU and macOS movie helper; invoked by GPU validation"]
    fn gpu_video_layer_uses_raw_frame_upload_and_matches_cpu_sampling() {
        let mut doc = crate::editor::blank();
        doc.composition_mut().width = 32;
        doc.composition_mut().height = 24;
        let layer_id = doc.composition().layers[0].id.clone();
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/media/Motion.mp4");
        doc.assets.push(crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(path.to_string_lossy().into_owned()),
            duration: Some(4.0),
            id: "gpu-video-fixture".into(),
            name: "GPU video fixture".into(),
            kind: "video".into(),
            size: [32.0, 24.0],
            color_linear: [1.0; 4],
        });
        let layer = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        layer.source = Some("gpu-video-fixture".into());
        layer.size = [24.0, 18.0];
        layer.position = [4.0, 3.0];
        layer.opacity = 0.8;
        crate::editor::feature(&mut doc, "project-items.v1");
        crate::editor::feature(&mut doc, "media-sources.v1");
        doc.validate().unwrap();

        let time = Time::new(1, 2).unwrap();
        let layer = doc
            .composition()
            .layers
            .iter()
            .find(|layer| layer.id == layer_id)
            .unwrap();
        let frame = gpu_layer_frame(&doc, layer, time, &|| false)
            .unwrap()
            .expect("supported video should use the raw resident frame route");
        let expected = matte_layer_cancelable(&doc, layer, time, 0, 0, true, &|| false).unwrap();
        let actual = frame.readback_image().unwrap();
        assert_eq!((actual.width, actual.height, actual.time), (32, 24, time));
        for (index, (actual, expected)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 3.0e-3,
                    "pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
    }

    #[test]
    #[ignore = "requires a native GPU; invoked by GPU validation"]
    fn gpu_motion_blur_accumulates_samples_without_cpu_pixel_fallback() {
        let mut doc = crate::editor::blank();
        crate::editor::feature(&mut doc, "motion-blur.v1");
        {
            let composition = doc.composition_mut();
            composition.width = 16;
            composition.height = 12;
            composition.motion_blur.enabled = true;
            composition.motion_blur.samples = 4;
            composition.motion_blur.shutter_angle = 360.0;
            let layer = &mut composition.layers[0];
            layer.motion_blur = true;
            layer.size = [4.0, 4.0];
            layer.opacity = 0.75;
            layer.tracks = vec![crate::document::Track {
                property: "position".into(),
                interpolation: "linear".into(),
                keys: vec![
                    crate::document::Key {
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!([2.0, 4.0]),
                        tangents: None,
                    },
                    crate::document::Key {
                        time: Time::new(1, 1).unwrap(),
                        value: serde_json::json!([10.0, 4.0]),
                        tangents: None,
                    },
                ],
            }];
        }
        doc.validate().unwrap();
        let time = Time::new(1, 2).unwrap();
        let cpu = at_time(&doc, time).unwrap();
        let gpu = at_time_gpu_cancelable(&doc, time, &|| false).unwrap();
        let actual = gpu.readback_image().unwrap();
        assert_eq!((actual.width, actual.height, actual.time), (16, 12, time));
        for (index, (actual, expected)) in actual.pixels.iter().zip(&cpu.pixels).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 2.0e-5,
                    "pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
    }

    #[test]
    #[ignore = "requires a native GPU; invoked by GPU validation"]
    fn gpu_track_matte_matches_cpu_and_keeps_hidden_matte_source_off_canvas() {
        let mut doc = crate::editor::blank();
        crate::editor::feature(&mut doc, "blend-mattes.v1");
        {
            let composition = doc.composition_mut();
            composition.width = 16;
            composition.height = 12;
            let main_id = composition.layers[0].id.clone();
            let mut main = composition.layers[0].clone();
            main.size = [8.0, 8.0];
            main.position = [2.0, 2.0];
            main.color_linear = [0.2, 0.6, 0.9, 1.0];

            let mut matte = main.clone();
            matte.id = "gpu-matte-source".into();
            matte.name = "GPU matte source".into();
            matte.size = [4.0, 8.0];
            matte.position = [4.0, 2.0];
            matte.color_linear = [1.0, 1.0, 1.0, 0.5];
            matte.visible = false;
            main.matte = Some(crate::document::TrackMatte {
                layer: matte.id.clone(),
                mode: "alpha".into(),
            });

            composition.layers[0] = main;
            composition.layers.push(matte);
            composition.layer_order = vec![main_id, "gpu-matte-source".into()];
        }
        doc.validate().unwrap();
        let time = Time::new(1, 2).unwrap();
        let cpu = at_time(&doc, time).unwrap();
        let gpu = at_time_gpu_cancelable(&doc, time, &|| false).unwrap();
        let actual = gpu.readback_image().unwrap();
        assert_eq!((actual.width, actual.height, actual.time), (16, 12, time));
        for (index, (actual, expected)) in actual.pixels.iter().zip(&cpu.pixels).enumerate() {
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected[channel]).abs() < 2.0e-5,
                    "pixel {index}, channel {channel}: GPU {} != CPU {}",
                    actual[channel],
                    expected[channel]
                );
            }
        }
    }

    #[test]
    #[ignore = "requires a native GPU; compares isolated 3D track mattes against the CPU scene renderer"]
    fn native_3d_track_matte_modes_render_hidden_scene_source_on_gpu() {
        let _runtime_guard = crate::plugin_api::external_runtime_test_guard();
        struct PluginReset(std::path::PathBuf);
        impl Drop for PluginReset {
            fn drop(&mut self) {
                let empty = self.0.join("empty");
                let _ = crate::plugin_api::configure_external_effects(
                    empty,
                    std::collections::BTreeSet::new(),
                );
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let plugin_root = std::env::temp_dir().join(format!(
            "afs-3d-matte-effects-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let packages = plugin_root.join("packages");
        let empty = plugin_root.join("empty");
        let exposure_dir = packages.join("external-exposure");
        std::fs::create_dir_all(&exposure_dir).unwrap();
        std::fs::create_dir_all(&empty).unwrap();
        let plugin_source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/plugins/external-exposure");
        for file in [crate::plugin_api::MANIFEST_FILE, "external_exposure.wgsl"] {
            std::fs::copy(plugin_source.join(file), exposure_dir.join(file)).unwrap();
        }
        crate::plugin_api::configure_external_effects(
            &packages,
            std::collections::BTreeSet::from(["studio.aetherflow.exposure".to_owned()]),
        )
        .unwrap();
        let _plugin_reset = PluginReset(plugin_root);
        let mut doc = crate::editor::blank();
        crate::editor::feature(&mut doc, "blend-mattes.v1");
        crate::editor::feature(&mut doc, "scene-3d.v1");
        crate::editor::feature(&mut doc, "object-transform-3d.v1");
        crate::editor::feature(&mut doc, "color-effects.v1");
        doc.composition_mut().width = 48;
        doc.composition_mut().height = 36;
        crate::precision::set(&mut doc, 32).unwrap();
        let (doc, consumer_id) = crate::primitives::add(&doc, "cube").unwrap();
        let (mut doc, matte_id) = crate::primitives::add(&doc, "cube").unwrap();
        doc = crate::scene3d::add_camera(&doc).unwrap().0;
        {
            let composition = doc.composition_mut();
            let consumer_index = composition
                .layers
                .iter()
                .position(|layer| layer.id == consumer_id)
                .unwrap();
            let matte_index = composition
                .layers
                .iter()
                .position(|layer| layer.id == matte_id)
                .unwrap();
            {
                let consumer = &mut composition.layers[consumer_index];
                consumer.object_transform.as_mut().unwrap().position = [21.0, 18.0, 0.0];
                consumer.object_transform.as_mut().unwrap().scale = [1.1, 0.9, 1.0];
                consumer.matte = Some(crate::document::TrackMatte {
                    layer: matte_id.clone(),
                    mode: "alpha".into(),
                });
            }
            let matte = &mut composition.layers[matte_index];
            matte.visible = false;
            matte.opacity = 0.65;
            matte.object_transform.as_mut().unwrap().position = [25.0, 18.0, 0.0];
            matte.object_transform.as_mut().unwrap().scale = [0.72, 1.15, 1.0];
            let mut exposure = crate::effects::default_effect("exposure");
            exposure.amount = 0.2;
            composition.layers[consumer_index].effects.push(exposure);
            for layer in &mut composition.layers {
                if layer.id != consumer_id
                    && layer.id != matte_id
                    && layer.camera.is_none()
                    && layer.light.is_none()
                {
                    layer.visible = false;
                }
            }
        }
        doc.validate().unwrap();
        let time = Time::new(1, 2).unwrap();
        let mut mode_outputs = Vec::new();
        for mode in ["alpha", "alpha-inverted", "luma", "luma-inverted"] {
            doc.composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == consumer_id)
                .unwrap()
                .matte
                .as_mut()
                .unwrap()
                .mode = mode.into();
            doc.validate().unwrap();
            let before = doc.serialize().unwrap();
            let expected = at_time(&doc, time).unwrap();
            let actual = at_time_gpu_cancelable(&doc, time, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
            assert_eq!((actual.width, actual.height, actual.time), (48, 36, time));
            assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
            mode_outputs.push(actual.pixels.clone());
            for (index, (gpu, cpu)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
                for channel in 0..4 {
                    assert!(
                        (gpu[channel] - cpu[channel]).abs() <= 3.0e-5,
                        "mode {mode}, pixel {index}, channel {channel}: GPU {} != CPU {}",
                        gpu[channel],
                        cpu[channel]
                    );
                }
            }
            let consumer = doc
                .composition()
                .layers
                .iter()
                .find(|layer| layer.id == consumer_id)
                .unwrap();
            let full_target = RenderTarget::full(doc.composition());
            let full_layer = gpu_layer_frame_with_matte_target_depth(
                &doc,
                consumer,
                time,
                0,
                full_target,
                &|| false,
            )
            .unwrap()
            .unwrap()
            .readback_image()
            .unwrap();
            for (index, (gpu, cpu)) in full_layer.pixels.iter().zip(&expected.pixels).enumerate() {
                for channel in 0..4 {
                    assert!(
                        (gpu[channel] - cpu[channel]).abs() <= 3.0e-5,
                        "mode {mode}, full matte-source pixel {index}, channel {channel}: GPU {} != CPU {}",
                        gpu[channel],
                        cpu[channel]
                    );
                }
            }
            for divisor in [1, 2, 4] {
                let target = RenderTarget::for_composition(doc.composition(), divisor).unwrap();
                let reduced = gpu_layer_frame_with_matte_target_depth(
                    &doc,
                    consumer,
                    time,
                    0,
                    target,
                    &|| false,
                )
                .unwrap()
                .unwrap()
                .readback_image()
                .unwrap();
                assert_eq!(
                    (reduced.width, reduced.height),
                    (target.extent[0], target.extent[1]),
                    "matte target divisor {divisor}"
                );
                for y in 0..target.extent[1] {
                    for x in 0..target.extent[0] {
                        let mut cpu = [0.0f32; 4];
                        let x0 = x * doc.composition().width / target.extent[0];
                        let x1 = (x + 1) * doc.composition().width / target.extent[0];
                        let y0 = y * doc.composition().height / target.extent[1];
                        let y1 = (y + 1) * doc.composition().height / target.extent[1];
                        let count = ((x1 - x0) * (y1 - y0)) as f32;
                        for source_y in y0..y1 {
                            for source_x in x0..x1 {
                                let pixel = expected.pixels
                                    [(source_y * doc.composition().width + source_x) as usize];
                                for channel in 0..4 {
                                    cpu[channel] += pixel[channel] / count;
                                }
                            }
                        }
                        let gpu = reduced.pixels[(y * target.extent[0] + x) as usize];
                        for channel in 0..4 {
                            assert!(
                                (gpu[channel] - cpu[channel]).abs() <= 3.0e-5,
                                "mode {mode}, divisor {divisor}, pixel ({x},{y}), channel {channel}: GPU {} != CPU {}",
                                gpu[channel],
                                cpu[channel]
                            );
                        }
                    }
                }
            }
            assert_eq!(doc.serialize().unwrap(), before);
        }
        for (a, b, label) in [
            (&mode_outputs[0], &mode_outputs[1], "alpha inversion"),
            (&mode_outputs[2], &mode_outputs[3], "luma inversion"),
        ] {
            let delta = a
                .iter()
                .zip(b)
                .flat_map(|(a, b)| a.iter().zip(b).map(|(a, b)| (a - b).abs()))
                .fold(0.0_f32, f32::max);
            assert!(delta > 0.01, "3D matte {label} had no visible effect");
        }

        // Exercise the supported prepared source-plane route for a shaped,
        // masked 3D matte. scene3d renders the solid locally through the
        // resident 2D source stage before projecting that result into the
        // scene. The CPU matte renderer remains the independent oracle.
        let mut shaped_masked = doc.clone();
        let source = shaped_masked
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == matte_id)
            .unwrap();
        source.kind = "solid".into();
        source.source = None;
        source.size = [23.0, 17.0];
        source.color_linear = [0.8, 0.25, 0.1, 1.0];
        source.shape = Some(crate::document::Shape {
            kind: "ellipse".into(),
            points: vec![[1.0, 1.0], [22.0, 16.0]],
        });
        source.masks.push(crate::document::Mask {
            id: None,
            name: None,
            shape: crate::document::Shape {
                kind: "rectangle".into(),
                points: vec![[4.0, 0.0], [20.0, 17.0]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 0.72,
            feather: 0.0,
            feather_y: None,
            expansion: 0.0,
        });
        crate::editor::feature(&mut shaped_masked, "shape-masks.v1");
        if let Some(mut surface) = crate::lighting::surface(&shaped_masked, &matte_id) {
            // This fixture exercises the legacy unlit source-plane branch;
            // leaving the primitive's material enabled would instead request
            // the deliberately unsupported lit prepared-plane route.
            surface.enabled = false;
            surface.transmission = 0.0;
            crate::lighting::set(&mut shaped_masked, &matte_id, surface, Default::default())
                .unwrap();
        }
        shaped_masked
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == consumer_id)
            .unwrap()
            .effects
            .clear();
        shaped_masked.validate().unwrap();
        for mode in ["alpha", "alpha-inverted", "luma", "luma-inverted"] {
            shaped_masked
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == consumer_id)
                .unwrap()
                .matte
                .as_mut()
                .unwrap()
                .mode = mode.into();
            shaped_masked.validate().unwrap();
            let before = shaped_masked.serialize().unwrap();
            let expected = at_time(&shaped_masked, time).unwrap();
            reset_cpu_pixel_path_counters();
            let actual = at_time_gpu_cancelable(&shaped_masked, time, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
            assert_eq!((actual.width, actual.height, actual.time), (48, 36, time));
            assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
            assert!(actual
                .pixels
                .iter()
                .any(|pixel| pixel[3] > 0.0 && pixel[3] < 0.99));
            for (index, (gpu, cpu)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
                for channel in 0..4 {
                    assert!(
                        (gpu[channel] - cpu[channel]).abs() <= 3.0e-5,
                        "shaped/masked 3D matte {mode} pixel {index}, channel {channel}: GPU {} != CPU {}",
                        gpu[channel],
                        cpu[channel]
                    );
                }
            }
            for divisor in [1, 2, 4] {
                let target =
                    RenderTarget::for_composition(shaped_masked.composition(), divisor).unwrap();
                let reduced = gpu_layer_frame_with_matte_target_depth(
                    &shaped_masked,
                    shaped_masked
                        .composition()
                        .layers
                        .iter()
                        .find(|layer| layer.id == consumer_id)
                        .unwrap(),
                    time,
                    0,
                    target,
                    &|| false,
                )
                .unwrap()
                .unwrap()
                .readback_image()
                .unwrap();
                assert_eq!(
                    (reduced.width, reduced.height),
                    (target.extent[0], target.extent[1])
                );
                for y in 0..target.extent[1] {
                    for x in 0..target.extent[0] {
                        let x0 = x * 48 / target.extent[0];
                        let x1 = (x + 1) * 48 / target.extent[0];
                        let y0 = y * 36 / target.extent[1];
                        let y1 = (y + 1) * 36 / target.extent[1];
                        let count = ((x1 - x0) * (y1 - y0)) as f32;
                        let mut expected_pixel = [0.0f32; 4];
                        for source_y in y0..y1 {
                            for source_x in x0..x1 {
                                let pixel = expected.pixels[(source_y * 48 + source_x) as usize];
                                for channel in 0..4 {
                                    expected_pixel[channel] += pixel[channel] / count;
                                }
                            }
                        }
                        let gpu_pixel = reduced.pixels[(y * target.extent[0] + x) as usize];
                        for channel in 0..4 {
                            assert!(
                                (gpu_pixel[channel] - expected_pixel[channel]).abs() <= 3.0e-5,
                                "shaped/masked 3D matte {mode} divisor {divisor} pixel ({x},{y}) channel {channel}: GPU {} != CPU area mean {}",
                                gpu_pixel[channel],
                                expected_pixel[channel]
                            );
                        }
                    }
                }
            }
            assert_eq!(cpu_pixel_path_counters(), CpuPixelPathCounters::default());
            assert_eq!(shaped_masked.serialize().unwrap(), before);
        }

        // Exercise the same supported plane route with actual nonuniform image
        // pixels as the hidden 3D matte source, including its shape and mask.
        let image_root = std::env::temp_dir().join(format!(
            "afs-3d-image-matte-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&image_root).unwrap();
        let image_path = image_root.join("nonuniform-matte.png");
        let matte_image = image::RgbaImage::from_fn(23, 17, |x, y| {
            image::Rgba([
                ((x * 37 + y * 13) % 256) as u8,
                ((x * 11 + y * 53) % 256) as u8,
                ((x * 19 + y * 29) % 256) as u8,
                (64 + (x * 7 + y * 9) % 192) as u8,
            ])
        });
        matte_image.save(&image_path).unwrap();
        let mut image_masked = shaped_masked.clone();
        image_masked.assets.push(crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            shape: None,
            path: Some(image_path.to_string_lossy().into_owned()),
            duration: None,
            id: "nonuniform-3d-matte-image".into(),
            name: "Nonuniform 3D matte image".into(),
            kind: "image".into(),
            size: [23.0, 17.0],
            color_linear: [1.0; 4],
        });
        let image_source = image_masked
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == matte_id)
            .unwrap();
        image_source.source = Some("nonuniform-3d-matte-image".into());
        crate::editor::feature(&mut image_masked, "project-items.v1");
        crate::editor::feature(&mut image_masked, "media-sources.v1");
        image_masked.validate().unwrap();
        for mode in ["alpha", "alpha-inverted", "luma", "luma-inverted"] {
            image_masked
                .composition_mut()
                .layers
                .iter_mut()
                .find(|layer| layer.id == consumer_id)
                .unwrap()
                .matte
                .as_mut()
                .unwrap()
                .mode = mode.into();
            image_masked.validate().unwrap();
            let before = image_masked.serialize().unwrap();
            let expected = at_time(&image_masked, time).unwrap();
            reset_cpu_pixel_path_counters();
            let actual = at_time_gpu_cancelable(&image_masked, time, &|| false)
                .unwrap()
                .readback_image()
                .unwrap();
            assert_eq!((actual.width, actual.height, actual.time), (48, 36, time));
            assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
            assert!(actual
                .pixels
                .iter()
                .any(|pixel| pixel[3] > 0.0 && pixel[3] < 0.99));
            for (index, (gpu, cpu)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
                for channel in 0..4 {
                    assert!(
                        (gpu[channel] - cpu[channel]).abs() <= 3.0e-5,
                        "image 3D matte {mode} pixel {index}, channel {channel}: GPU {} != CPU {}",
                        gpu[channel],
                        cpu[channel]
                    );
                }
            }
            assert_eq!(cpu_pixel_path_counters(), CpuPixelPathCounters::default());
            assert_eq!(image_masked.serialize().unwrap(), before);
        }
        std::fs::remove_dir_all(image_root).unwrap();
    }

    #[test]
    fn cancelable_cpu_render_matches_uncancelled_pixels() {
        let doc = crate::editor::demo();
        let time = Time::new(1, 2).unwrap();
        let expected = at_time(&doc, time).unwrap();
        let actual = at_time_cancelable(&doc, time, &|| false).unwrap();
        assert_eq!(actual.width, expected.width);
        assert_eq!(actual.height, expected.height);
        assert_eq!(actual.time, expected.time);
        assert_eq!(actual.pixels, expected.pixels);
    }

    #[test]
    fn raster_checkpoints_return_a_typed_superseded_error() {
        let doc = crate::editor::demo();
        let checks = std::cell::Cell::new(0usize);
        let error = at_time_cancelable(&doc, Time::new(1, 2).unwrap(), &|| {
            let count = checks.get() + 1;
            checks.set(count);
            count >= 5
        })
        .unwrap_err();
        assert_eq!(error.code, "RENDER_SUPERSEDED");
        assert!(checks.get() >= 5);
    }

    #[test]
    fn graph_source_recursion_inherits_cancellation_and_keeps_pixel_parity() {
        let mut doc = crate::editor::blank();
        let layer_id = doc.composition().layers[0].id.clone();
        let mut graph = crate::node_graph::Graph::default();
        let mut source = crate::node_graph::new_node(&graph, "source");
        source.layer = Some(layer_id);
        let source_id = source.id.clone();
        graph.nodes.push(source);
        let mut output = crate::node_graph::new_node(&graph, "output");
        output.source = Some(source_id);
        graph.nodes.push(output);
        graph.enabled = true;
        crate::node_graph::store(&mut doc, &graph);
        doc.validate().unwrap();

        let time = Time::new(1, 2).unwrap();
        let expected = at_time(&doc, time).unwrap();
        let actual = at_time_cancelable(&doc, time, &|| false).unwrap();
        assert_eq!(actual.pixels, expected.pixels);

        let checks = std::cell::Cell::new(0usize);
        let error = at_time_cancelable(&doc, time, &|| {
            let count = checks.get() + 1;
            checks.set(count);
            count >= 5
        })
        .unwrap_err();
        assert_eq!(error.code, "RENDER_SUPERSEDED");
    }

    #[test]
    fn motion_blur_sampling_inherits_cancellation() {
        let mut doc = crate::editor::demo();
        crate::editor::feature(&mut doc, "motion-blur.v1");
        let composition = doc.composition_mut();
        composition.motion_blur.enabled = true;
        composition.motion_blur.samples = 8;
        composition.layers[1].motion_blur = true;
        let checks = std::cell::Cell::new(0usize);
        let error = at_time_cancelable(&doc, Time::new(1, 2).unwrap(), &|| {
            let count = checks.get() + 1;
            checks.set(count);
            count >= 4
        })
        .unwrap_err();
        assert_eq!(error.code, "RENDER_SUPERSEDED");
    }

    #[test]
    fn layer_contribution_stack_override_matches_canonical_composition() {
        let mut doc = crate::editor::demo();
        let time = Time::new(1, 2).unwrap();
        crate::editor::feature(&mut doc, "blend-mattes.v1");
        crate::editor::feature(&mut doc, "transform-2d.v1");
        {
            let composition = doc.composition_mut();
            composition.layers[0].position = [18., 9.];
            composition.layers[0].transform.scale = [0.8, 1.1];
            composition.layers[0].transform.rotation = 11.;
            composition.layers[1].tracks = vec![crate::document::Track {
                property: "position".into(),
                interpolation: "linear".into(),
                keys: vec![
                    crate::document::Key {
                        time: Time::new(0, 1).unwrap(),
                        value: serde_json::json!([220, 80]),
                        tangents: None,
                    },
                    crate::document::Key {
                        time: Time::new(1, 1).unwrap(),
                        value: serde_json::json!([250, 95]),
                        tangents: None,
                    },
                ],
            }];
            composition.layers[1].blend = "multiply".into();
            composition.layers[1].matte = Some(crate::document::TrackMatte {
                layer: composition.layers[0].id.clone(),
                mode: "alpha".into(),
            });
        }
        doc.validate().unwrap();
        let expected = at_time(&doc, time).unwrap();
        let composition_id = doc.composition().id.clone();
        let layer_id = doc.composition().layers[1].id.clone();

        // A custom enabled graph can explicitly choose the Timeline Stack.
        // The contribution API must bypass only this active graph and preserve
        // the source document's canonical timeline behavior.
        let mut graph = crate::node_graph::Graph::default();
        let stack = crate::node_graph::new_node(&graph, "composition_stack");
        let stack_id = stack.id.clone();
        graph.nodes.push(stack);
        let mut output = crate::node_graph::new_node(&graph, "output");
        output.source = Some(stack_id);
        graph.nodes.push(output);
        graph.enabled = true;
        crate::node_graph::store(&mut doc, &graph);
        doc.validate().unwrap();

        let contribution =
            render_layer_contribution_cancelable(&doc, &composition_id, &layer_id, time, &|| false)
                .unwrap();
        assert_eq!(contribution.image.width, doc.composition().width);
        assert_eq!(contribution.image.height, doc.composition().height);
        assert_eq!(contribution.image.time, time);

        let actual =
            composite_layer_contribution_cancelable(&doc, time, &contribution, &|| false).unwrap();
        assert_eq!(actual.pixels, expected.pixels);
    }

    #[test]
    fn graph_layer_contribution_preserves_nested_render_depth_limit() {
        let mut doc = crate::editor::blank();
        let layer_id = doc.composition().layer_order[0].clone();
        let mut graph = crate::node_graph::Graph::default();
        let mut input = crate::node_graph::new_node(&graph, "layer_input");
        input.layer = Some(layer_id.clone());
        let input_id = input.id.clone();
        graph.nodes.push(input);
        let mut stack = crate::node_graph::new_node(&graph, "composition_stack");
        stack
            .layer_inputs
            .push(crate::node_graph::LayerInputBinding {
                layer_id,
                node_id: input_id,
            });
        let stack_id = stack.id.clone();
        graph.nodes.push(stack);
        let mut output = crate::node_graph::new_node(&graph, "output");
        output.source = Some(stack_id);
        graph.nodes.push(output);
        graph.enabled = true;
        crate::node_graph::store(&mut doc, &graph);
        doc.validate().unwrap();

        let error =
            crate::node_graph::render_cancelable(&doc, Time::new(0, 1).unwrap(), 8, &|| false)
                .unwrap_err();
        assert_eq!(error.code, "LIMIT_EXCEEDED");
    }

    #[test]
    fn layer_contribution_override_preserves_unaffected_3d_group() {
        let mut doc = crate::editor::demo();
        crate::editor::feature(&mut doc, "scene-3d.v1");
        crate::editor::feature(&mut doc, "object-transform-3d.v1");
        let time = Time::new(1, 2).unwrap();
        let composition_id = doc.composition().id.clone();
        let target_id = doc.composition().layers[1].id.clone();
        {
            let composition = doc.composition_mut();
            composition.layers[0].scene_3d = true;
            composition.layers[0].object_transform = Some(Default::default());
            composition.layers[1].opacity = 0.5;
        }
        doc.validate().unwrap();
        let expected = at_time(&doc, time).unwrap();
        let mut graph = crate::node_graph::Graph::default();
        let stack = crate::node_graph::new_node(&graph, "composition_stack");
        let stack_id = stack.id.clone();
        graph.nodes.push(stack);
        let mut output = crate::node_graph::new_node(&graph, "output");
        output.source = Some(stack_id);
        graph.nodes.push(output);
        graph.enabled = true;
        crate::node_graph::store(&mut doc, &graph);
        doc.validate().unwrap();
        let contribution =
            render_layer_contribution_cancelable(&doc, &composition_id, &target_id, time, &|| {
                false
            })
            .unwrap();
        let actual =
            composite_layer_contribution_cancelable(&doc, time, &contribution, &|| false).unwrap();
        assert_eq!(actual.pixels, expected.pixels);
        assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.));
    }

    #[test]
    fn layer_contribution_override_preserves_nested_composition_graphs() {
        let mut doc = crate::editor::demo();
        let mut child = doc.composition().clone();
        child.id = "contribution-nested".into();
        child.name = "Contribution nested".into();
        for layer in &mut child.layers {
            layer.id = format!("nested-{}", layer.id);
        }
        child.layer_order = child
            .layer_order
            .iter()
            .map(|id| format!("nested-{id}"))
            .collect();
        doc.compositions.push(child);
        crate::editor::feature(&mut doc, "composition-instances.v1");

        let mut child_graph = crate::node_graph::Graph::default();
        let stack = crate::node_graph::new_node(&child_graph, "composition_stack");
        let stack_id = stack.id.clone();
        child_graph.nodes.push(stack);
        let mut output = crate::node_graph::new_node(&child_graph, "output");
        output.source = Some(stack_id);
        child_graph.nodes.push(output);
        child_graph.enabled = true;
        crate::node_graph::store_for_composition(&mut doc, "contribution-nested", &child_graph);

        let (_, command) = crate::editor::instance(&doc, "contribution-nested").unwrap();
        let crate::session::Command::ReplaceDocument { document } = command else {
            unreachable!()
        };
        doc = document;
        let time = Time::new(1, 2).unwrap();
        let expected = at_time(&doc, time).unwrap();
        let composition_id = doc.composition().id.clone();
        let layer_id = doc.composition().layers[0].id.clone();

        let mut parent_graph = crate::node_graph::Graph::default();
        let stack = crate::node_graph::new_node(&parent_graph, "composition_stack");
        let stack_id = stack.id.clone();
        parent_graph.nodes.push(stack);
        let mut output = crate::node_graph::new_node(&parent_graph, "output");
        output.source = Some(stack_id);
        parent_graph.nodes.push(output);
        parent_graph.enabled = true;
        crate::node_graph::store(&mut doc, &parent_graph);
        doc.validate().unwrap();

        let contribution =
            render_layer_contribution_cancelable(&doc, &composition_id, &layer_id, time, &|| false)
                .unwrap();
        let actual =
            composite_layer_contribution_cancelable(&doc, time, &contribution, &|| false).unwrap();
        assert_eq!(actual.pixels, expected.pixels);
    }

    #[test]
    fn layer_replacement_does_not_change_canonical_matte_consumers() {
        let mut doc = crate::editor::demo();
        crate::editor::feature(&mut doc, "blend-mattes.v1");
        let time = Time::new(1, 2).unwrap();
        let composition_id = doc.composition().id.clone();
        let matte_source_id = doc.composition().layers[0].id.clone();
        {
            let composition = doc.composition_mut();
            composition.layers[1].matte = Some(crate::document::TrackMatte {
                layer: matte_source_id.clone(),
                mode: "alpha".into(),
            });
        }
        let expected = at_time(&doc, time).unwrap();
        let mut graph = crate::node_graph::Graph::default();
        let stack = crate::node_graph::new_node(&graph, "composition_stack");
        let stack_id = stack.id.clone();
        graph.nodes.push(stack);
        let mut output = crate::node_graph::new_node(&graph, "output");
        output.source = Some(stack_id);
        graph.nodes.push(output);
        graph.enabled = true;
        crate::node_graph::store(&mut doc, &graph);
        doc.validate().unwrap();

        let contribution = render_layer_contribution_cancelable(
            &doc,
            &composition_id,
            &matte_source_id,
            time,
            &|| false,
        )
        .unwrap();
        let actual =
            composite_layer_contribution_cancelable(&doc, time, &contribution, &|| false).unwrap();
        assert_eq!(actual.pixels, expected.pixels);
    }

    #[test]
    fn layer_contribution_rejects_other_snapshot_and_wrong_time() {
        let doc = crate::editor::demo();
        let time = Time::new(1, 2).unwrap();
        let mut contribution = render_layer_contribution_cancelable(
            &doc,
            &doc.composition().id,
            &doc.composition().layers[0].id,
            time,
            &|| false,
        )
        .unwrap();

        let other_snapshot = doc.clone();
        let error =
            composite_layer_contribution_cancelable(&other_snapshot, time, &contribution, &|| {
                false
            })
            .unwrap_err();
        assert_eq!(error.code, "STALE_LAYER_CONTRIBUTION");

        contribution.image.pixels.pop();
        let error = composite_layer_contribution_cancelable(&doc, time, &contribution, &|| false)
            .unwrap_err();
        assert_eq!(error.code, "INVALID_LAYER_CONTRIBUTION");

        let error = composite_layer_contribution_cancelable(
            &doc,
            Time::new(2, 3).unwrap(),
            &contribution,
            &|| false,
        )
        .unwrap_err();
        assert_eq!(error.code, "STALE_LAYER_CONTRIBUTION");
    }
}

#[cfg(test)]
mod imported_vector_gpu_tests {
    use super::*;

    fn high_resolution_source(width: u32, height: u32, mode: &str) -> image::DynamicImage {
        match mode {
            "png8" => {
                image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(width, height, |x, y| {
                    let alpha = match (x * 17 + y * 31) % 19 {
                        0 => 0,
                        1 => 64,
                        2 => 128,
                        _ => 255,
                    };
                    image::Rgba([
                        (x * 29 + y * 3) as u8,
                        (x * 5 + y * 23) as u8,
                        (x * 11 + y * 7) as u8,
                        alpha,
                    ])
                }))
            }
            "png16" => image::DynamicImage::ImageRgba16(image::ImageBuffer::<
                image::Rgba<u16>,
                Vec<u16>,
            >::from_fn(
                width,
                height,
                |x, y| {
                    let alpha = match (x * 17 + y * 31) % 19 {
                        0 => 0,
                        1 => 16384,
                        2 => 32768,
                        _ => 65535,
                    };
                    image::Rgba([
                        (x * 997 + y * 73) as u16,
                        (x * 193 + y * 409) as u16,
                        (x * 541 + y * 277) as u16,
                        alpha,
                    ])
                },
            )),
            "exr32" => image::DynamicImage::ImageRgba32F(image::Rgba32FImage::from_fn(
                width,
                height,
                |x, y| {
                    let alpha = match (x * 17 + y * 31) % 19 {
                        0 => 0.0,
                        1 => 0.25,
                        2 => 0.5,
                        _ => 1.0,
                    };
                    image::Rgba([
                        (x % 97) as f32 / 37.0,
                        (y % 113) as f32 / 43.0,
                        ((x + y) % 127) as f32 / 53.0,
                        alpha,
                    ])
                },
            )),
            _ => unreachable!(),
        }
    }

    fn assert_high_resolution_still_matches_legacy_thumbnail(root: &std::path::Path, format: &str) {
        let source_width = 1921;
        let source_height = 1081;
        let path = root.join(format!(
            "high-resolution-{format}.{}",
            if format == "exr32" { "exr" } else { "png" }
        ));
        high_resolution_source(source_width, source_height, format)
            .save(&path)
            .unwrap();
        let item = crate::media::import(
            &path,
            &root.join(format!("Media-{format}")),
            format!("still-{format}"),
        )
        .unwrap();
        let [target_width, target_height] =
            crate::gpu_particle_pixels::legacy_thumbnail_dimensions(source_width, source_height)
                .unwrap();
        assert_eq!([target_width, target_height], [1919, 1080]);
        assert_eq!(
            item.size,
            [f64::from(target_width), f64::from(target_height)]
        );

        let mut doc = crate::editor::blank();
        doc.composition_mut().width = target_width;
        doc.composition_mut().height = target_height;
        crate::editor::feature(&mut doc, "project-items.v1");
        crate::editor::feature(&mut doc, "media-sources.v1");
        if format == "exr32" {
            crate::precision::set(&mut doc, 32).unwrap();
        }
        let layer = &mut doc.composition_mut().layers[0];
        layer.source = Some(item.id.clone());
        layer.position = [0.0, 0.0];
        layer.size = item.size;
        layer.tracks.clear();
        layer.effects.clear();
        layer.opacity = 1.0;
        doc.assets.push(item);
        doc.validate().unwrap();

        let time = Time::new(0, 24).unwrap();
        crate::media::purge_caches();
        crate::media::reset_cpu_image_raster_pixel_counters();
        reset_cpu_pixel_path_counters();
        let expected = at_time(&doc, time).unwrap();
        assert_eq!(
            [expected.width, expected.height],
            [target_width, target_height]
        );
        let cpu = crate::media::cpu_image_raster_pixel_counters();
        assert!(
            cpu.thumbnail_pixels > 0,
            "CPU oracle did not exercise thumbnailing: {cpu:?}"
        );
        assert!(
            cpu.channel_conversion_pixels > 0,
            "CPU oracle did not exercise conversion: {cpu:?}"
        );
        assert!(cpu_pixel_path_counters().reference_render_calls > 0);

        crate::media::purge_caches();
        crate::media::reset_cpu_image_raster_pixel_counters();
        reset_cpu_pixel_path_counters();
        let actual_frame = at_time_gpu_cancelable(&doc, time, &|| false).unwrap();
        assert_eq!(
            (
                actual_frame.width(),
                actual_frame.height(),
                actual_frame.time()
            ),
            (target_width, target_height, time),
            "production GPU still-image route must retain the legacy thumbnail dimensions"
        );
        let actual = actual_frame.readback_image().unwrap();
        assert_eq!(
            crate::media::cpu_image_raster_pixel_counters(),
            crate::media::CpuImageRasterPixelCounters::default(),
            "resident still-image rendering must not CPU-thumbnail or convert pixels"
        );
        assert_eq!(cpu_pixel_path_counters(), CpuPixelPathCounters::default());
        let tolerance = if format == "exr32" { 3.0e-4 } else { 0.004 };
        for (index, (actual, expected)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
            for channel in 0..4 {
                let delta = (actual[channel] - expected[channel]).abs();
                assert!(
                    delta <= tolerance,
                    "{format} still pixel {index}, channel {channel}: GPU {:?} != legacy CPU {:?} (delta {delta}, tolerance {tolerance})",
                    actual,
                    expected
                );
            }
        }
    }

    #[test]
    #[ignore = "requires a native GPU adapter; compares production still-image rendering to the legacy CPU thumbnail contract"]
    fn native_high_resolution_stills_preserve_legacy_thumbnail_pixels_and_counters() {
        let _cache_test_guard = crate::media::media_cache_test_guard();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-still-thumbnail-gpu-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        struct DropDirectory(std::path::PathBuf);
        impl Drop for DropDirectory {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = DropDirectory(root.clone());

        for format in ["png8", "png16", "exr32"] {
            assert_high_resolution_still_matches_legacy_thumbnail(&root, format);
        }
    }

    #[test]
    #[ignore = "requires native GPU; verifies imported SVG project items stay on the resident source path"]
    fn native_imported_vector_item_matches_cpu_reference_without_cpu_rasterization() {
        let root = std::env::temp_dir().join(format!(
            "aetherflow-imported-vector-gpu-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        struct DropDirectory(std::path::PathBuf);
        impl Drop for DropDirectory {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = DropDirectory(root.clone());

        let png8 = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAFklEQVR4nGP4z8DwHwgbGIC0w38gDwA+Gga7gEXrwwAAAABJRU5ErkJggg==";
        let svg_path = root.join("project-vector.svg");
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="8" viewBox="0 0 12 8"><defs><linearGradient id="g" x1="0" y1="0" x2="12" y2="0"><stop offset="0" stop-color="#2040a0"/><stop offset="1" stop-color="#f0c060"/></linearGradient></defs><g opacity="0.65"><rect x="0" y="0" width="12" height="8" fill="url(#g)"/><image x="4" y="2" width="4" height="4" image-rendering="pixelated" href="data:image/png;base64,{png8}"/></g></svg>"##
        );
        std::fs::write(&svg_path, svg.as_bytes()).unwrap();
        crate::media::reset_cpu_image_raster_pixel_counters();
        let imported =
            crate::media::import(&svg_path, &root, "imported-vector-fixture".into()).unwrap();
        assert_eq!(imported.size, [12.0, 8.0]);
        assert_eq!(
            crate::media::cpu_image_raster_pixel_counters(),
            crate::media::CpuImageRasterPixelCounters::default(),
            "vector import should parse dimensions without rasterizing pixels"
        );

        let mut doc = crate::editor::blank();
        doc.composition_mut().width = 20;
        doc.composition_mut().height = 14;
        doc.assets.push(imported);
        let layer = &mut doc.composition_mut().layers[0];
        layer.source = Some("imported-vector-fixture".into());
        layer.size = [12.0, 8.0];
        layer.position = [4.0, 3.0];
        layer.opacity = 0.8;
        crate::editor::feature(&mut doc, "project-items.v1");
        crate::editor::feature(&mut doc, "media-sources.v1");
        doc.validate().unwrap();

        let time = Time::new(5, 24).unwrap();
        crate::media::reset_cpu_image_raster_pixel_counters();
        reset_cpu_pixel_path_counters();
        let expected = at_time(&doc, time).unwrap();
        let cpu_work = crate::media::cpu_image_raster_pixel_counters();
        assert!(cpu_work.vector_raster_pixels >= 12 * 8);
        assert!(cpu_pixel_path_counters().reference_render_calls > 0);
        assert!(expected.pixels.iter().any(|pixel| pixel[3] > 0.0));

        crate::media::reset_cpu_image_raster_pixel_counters();
        reset_cpu_pixel_path_counters();
        let actual_frame = at_time_gpu_cancelable(&doc, time, &|| false).unwrap();
        assert_eq!(
            (
                actual_frame.width(),
                actual_frame.height(),
                actual_frame.time()
            ),
            (20, 14, time)
        );
        let actual = actual_frame.readback_image().unwrap();
        assert!(actual.pixels.iter().any(|pixel| pixel[3] > 0.0));
        assert_eq!(
            crate::media::cpu_image_raster_pixel_counters(),
            crate::media::CpuImageRasterPixelCounters::default(),
            "GPU vector project route must not invoke the CPU SVG rasterizer"
        );
        assert_eq!(
            cpu_pixel_path_counters(),
            CpuPixelPathCounters::default(),
            "GPU vector project route must not enter the CPU composition renderer"
        );
        for (index, (actual, expected)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
            for channel in 0..4 {
                let delta = (actual[channel] - expected[channel]).abs();
                assert!(
                    delta < 0.004,
                    "project vector pixel {index}, channel {channel}: GPU {} != CPU {} (delta {delta})",
                    actual[channel],
                    expected[channel]
                );
            }
        }

        let layer_id = doc.composition().layers[0].id.clone();
        let mut particle = crate::effects::default_effect("particles");
        particle.params.insert("burst_count".into(), 1.0);
        particle.params.insert("burst_time".into(), 0.0);
        particle.params.insert("lifetime".into(), 2.0);
        particle.sprite_source = Some(crate::document::ParticleSpriteSource::Image {
            asset_id: "imported-vector-fixture".into(),
        });
        crate::media::reset_cpu_image_raster_pixel_counters();
        reset_cpu_pixel_path_counters();
        let sprite = resolve_gpu_particle_sprite_inputs(
            &doc,
            &layer_id,
            &particle,
            [20, 14],
            time,
            0,
            &|| false,
        )
        .unwrap();
        let atlas = sprite
            .atlas
            .expect("imported SVG particle sprite should stay GPU-resident");
        assert_eq!(atlas.layers, 1);
        assert_eq!(sprite.sprite_size, Some([atlas.width, atlas.height]));
        assert_eq!(
            crate::media::cpu_image_raster_pixel_counters(),
            crate::media::CpuImageRasterPixelCounters::default()
        );
        assert_eq!(cpu_pixel_path_counters(), CpuPixelPathCounters::default());
    }
}

#[cfg(test)]
mod native_project_artwork_route_tests {
    use super::{
        at_time_gpu_cancelable, cpu_pixel_path_counters, gpu_vector_frame_cache_stats,
        reset_affine_blend_route_layers, reset_cpu_pixel_path_counters,
        reset_gpu_vector_frame_cache_stats, take_affine_blend_route_layers, CpuPixelPathCounters,
        GpuVectorFrameCacheStats,
    };
    use crate::{
        document::{Mask, Shape, Time},
        editor,
    };
    use std::sync::Mutex;

    static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());

    struct TempDirectory(std::path::PathBuf);

    impl Drop for TempDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn temp_directory(label: &str) -> TempDirectory {
        let path = std::env::temp_dir().join(format!(
            "afs-project-artwork-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).expect("temporary project source directory");
        TempDirectory(path)
    }

    struct ExposurePluginTemp {
        temp: TempDirectory,
        _runtime_guard: std::sync::MutexGuard<'static, ()>,
    }

    impl Drop for ExposurePluginTemp {
        fn drop(&mut self) {
            let empty = self.temp.0.join("empty");
            let _ = crate::plugin_api::configure_external_effects(
                empty,
                std::collections::BTreeSet::new(),
            );
        }
    }

    fn enable_exposure_for_test() -> ExposurePluginTemp {
        let runtime_guard = crate::plugin_api::external_runtime_test_guard();
        let temp = temp_directory("exposure-plugin");
        let package_root = temp.0.join("packages");
        let package = package_root.join("external-exposure");
        let empty = temp.0.join("empty");
        std::fs::create_dir_all(&package).expect("temporary exposure package");
        std::fs::create_dir_all(&empty).expect("empty plugin registry");
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/plugins/external-exposure");
        std::fs::copy(
            source.join(crate::plugin_api::MANIFEST_FILE),
            package.join(crate::plugin_api::MANIFEST_FILE),
        )
        .expect("copy exposure manifest");
        std::fs::copy(
            source.join("external_exposure.wgsl"),
            package.join("external_exposure.wgsl"),
        )
        .expect("copy exposure shader");
        crate::plugin_api::configure_external_effects(
            &package_root,
            std::collections::BTreeSet::from(["studio.aetherflow.exposure".to_owned()]),
        )
        .expect("register exposure test package");
        ExposurePluginTemp {
            temp,
            _runtime_guard: runtime_guard,
        }
    }

    fn project_for_asset(
        asset: crate::document::ProjectItem,
        width: u32,
        height: u32,
    ) -> crate::document::Document {
        let mut doc = editor::blank();
        doc.composition_mut().width = width;
        doc.composition_mut().height = height;
        doc.assets.push(asset.clone());
        let layer = &mut doc.composition_mut().layers[0];
        // ProjectItem source media is carried by `source`; the native layer
        // kind remains the valid composition `solid` kind.
        layer.kind = "solid".into();
        layer.source = Some(asset.id);
        layer.position = [0.0, 0.0];
        layer.size = [width as f64, height as f64];
        layer.tracks.clear();
        layer.effects.clear();
        layer.masks.clear();
        crate::editor::feature(&mut doc, "project-items.v1");
        crate::editor::feature(&mut doc, "media-sources.v1");
        doc
    }

    fn srgb_to_linear(value: u8) -> f32 {
        let value = value as f32 / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }

    #[test]
    #[ignore = "requires host Metal GPU and afs-movie; exercises PSD import through an actual project layer"]
    fn native_psd_project_layer_uses_resident_source_and_legacy_bytes() -> crate::Result<()> {
        let _lock = GPU_TEST_LOCK.lock().unwrap();
        let _context = crate::gpu_context::shared().expect("host GPU");
        let temp = temp_directory("psd-layer");
        let source_path = temp.0.join("source.psd");
        std::fs::write(&source_path, crate::media::gpu_test_rgb8_psd_2x2()).unwrap();
        let asset = crate::media::import(&source_path, &temp.0, "project-psd-source".into())?;
        assert_eq!(asset.kind, "image");
        assert_eq!(
            std::path::Path::new(asset.path.as_deref().unwrap())
                .extension()
                .and_then(std::ffi::OsStr::to_str),
            Some("psd"),
            "project keeps the original PSD source identity and extension"
        );
        let doc = project_for_asset(asset, 2, 2);
        doc.validate()?;
        let serialized = doc.serialize()?;
        let time = Time::new(0, 1)?;
        crate::media::reset_gpu_media_source_counters();
        crate::media::reset_cpu_image_raster_pixel_counters();
        reset_cpu_pixel_path_counters();
        crate::gpu_frame::reset_cpu_image_upload_calls();
        let frame = at_time_gpu_cancelable(&doc, time, &|| false)?;
        assert_eq!((frame.width(), frame.height(), frame.time()), (2, 2, time));
        let actual = frame.readback_image()?;
        let expected_bytes = [
            [120, 20, 6, 128],
            [10, 50, 90, 255],
            [4, 16, 24, 64],
            [0, 0, 0, 0],
        ];
        for (index, (actual, expected)) in actual.pixels.iter().zip(expected_bytes).enumerate() {
            let alpha = expected[3] as f32 / 255.0;
            let expected_linear = [
                srgb_to_linear(expected[0]) * alpha,
                srgb_to_linear(expected[1]) * alpha,
                srgb_to_linear(expected[2]) * alpha,
                alpha,
            ];
            for channel in 0..4 {
                assert!(
                    (actual[channel] - expected_linear[channel]).abs() < 2.0e-5,
                    "PSD project pixel {index}, channel {channel}: {} != {}",
                    actual[channel],
                    expected_linear[channel]
                );
            }
        }
        let counters = crate::media::gpu_media_source_counters();
        assert_eq!(counters.image_decode_cache_misses, 1);
        assert_eq!(counters.decoded_image_bytes, 16);
        assert!(counters.helper_transfer_bytes >= 16);
        assert_eq!(
            crate::media::cpu_image_raster_pixel_counters(),
            crate::media::CpuImageRasterPixelCounters {
                codec_decode_pixels: 4,
                ..crate::media::CpuImageRasterPixelCounters::default()
            },
            "the four decoded source pixels are codec input; CPU raster/channel transforms remain zero"
        );
        assert_eq!(cpu_pixel_path_counters(), CpuPixelPathCounters::default());
        assert_eq!(crate::gpu_frame::cpu_image_upload_calls(), 0);
        assert_eq!(doc.serialize()?, serialized);
        Ok(())
    }

    #[test]
    #[ignore = "requires host Metal GPU and afs-movie; exercises PDF import through an effected/masked project layer"]
    fn native_pdf_project_layer_uses_cached_resident_vector_source() -> crate::Result<()> {
        let _lock = GPU_TEST_LOCK.lock().unwrap();
        let _exposure_plugin = enable_exposure_for_test();
        let _context = crate::gpu_context::shared().expect("host GPU");
        let temp = temp_directory("pdf-layer");
        let source_path = temp.0.join("source.pdf");
        std::fs::write(
            &source_path,
            crate::media::gpu_test_filled_pdf("1 0 0 rg 0 0 64 36 re f\n"),
        )
        .unwrap();
        let asset = crate::media::import(&source_path, &temp.0, "project-pdf-source".into())?;
        assert_eq!(asset.kind, "image");
        assert_eq!(
            std::path::Path::new(asset.path.as_deref().unwrap())
                .extension()
                .and_then(std::ffi::OsStr::to_str),
            Some("pdf"),
            "project keeps the original PDF source identity and extension"
        );
        let mut doc = project_for_asset(asset, 64, 36);
        let layer = &mut doc.composition_mut().layers[0];
        layer.opacity = 0.5;
        layer.masks = vec![Mask {
            id: None,
            name: None,
            shape: Shape {
                kind: "rectangle".into(),
                points: vec![[0.0, 0.0], [48.0, 36.0]],
            },
            inverted: false,
            enabled: true,
            mode: "intersect".into(),
            opacity: 1.0,
            feather: 0.0,
            feather_y: None,
            expansion: 0.0,
        }];
        let mut exposure = crate::effects::default_effect("studio.aetherflow.exposure");
        exposure.id = Some("project-pdf-exposure".into());
        exposure.amount = -1.0;
        layer.effects.push(exposure);
        crate::editor::feature(&mut doc, "shape-masks.v1");
        crate::editor::feature(&mut doc, "color-effects.v1");
        crate::editor::feature(&mut doc, "image-effects.v1");
        crate::editor::feature(&mut doc, "effect-identities.v1");
        doc.validate()?;
        let serialized = doc.serialize()?;
        let time = Time::new(0, 1)?;
        crate::media::reset_gpu_media_source_counters();
        crate::media::reset_cpu_image_raster_pixel_counters();
        reset_cpu_pixel_path_counters();
        reset_gpu_vector_frame_cache_stats();
        let frame = at_time_gpu_cancelable(&doc, time, &|| false)?;
        assert_eq!(
            (frame.width(), frame.height(), frame.time()),
            (64, 36, time)
        );
        let actual = frame.readback_image()?;
        for y in 0..36usize {
            for x in 0..64usize {
                let pixel = actual.pixels[y * 64 + x];
                let expected = if x < 48 {
                    [0.25f32, 0.0, 0.0, 0.5]
                } else {
                    [0.0f32; 4]
                };
                for channel in 0..4 {
                    assert!(
                        (pixel[channel] - expected[channel]).abs() < 2.0e-5,
                        "PDF project pixel ({x},{y}) channel {channel}: {} != {}",
                        pixel[channel],
                        expected[channel]
                    );
                }
            }
        }
        let counters = crate::media::gpu_media_source_counters();
        assert_eq!(counters.native_artwork_renders, 1);
        assert!(counters.helper_transfer_bytes > 0);
        assert_eq!(
            crate::media::cpu_image_raster_pixel_counters(),
            crate::media::CpuImageRasterPixelCounters::default()
        );
        assert_eq!(cpu_pixel_path_counters(), CpuPixelPathCounters::default());
        let later_time = Time::new(1, 24)?;
        let later = at_time_gpu_cancelable(&doc, later_time, &|| false)?;
        assert_eq!(later.time(), later_time);
        assert_eq!(
            gpu_vector_frame_cache_stats(),
            GpuVectorFrameCacheStats { hits: 1, misses: 1 },
            "static PDF source pixels are reused across frame times"
        );
        assert_eq!(
            crate::media::gpu_media_source_counters().native_artwork_renders,
            1,
            "the second frame time must retime the cached static PDF frame"
        );
        assert_eq!(doc.serialize()?, serialized);
        Ok(())
    }

    #[test]
    #[ignore = "requires host Metal GPU; proves composition sources stay on the generic nested-composition route"]
    fn native_affine_blend_does_not_flatten_solid_kind_composition_instances() -> crate::Result<()>
    {
        let _lock = GPU_TEST_LOCK.lock().unwrap();
        let _context = crate::gpu_context::shared().expect("host GPU");
        let mut doc = editor::blank();
        doc.composition_mut().width = 4;
        doc.composition_mut().height = 4;
        for layer in &mut doc.composition_mut().layers {
            layer.visible = false;
        }
        let mut child = doc.composition().clone();
        child.id = "affine-nested-child".into();
        child.name = "Affine nested child".into();
        child.width = 4;
        child.height = 4;
        child.layers.truncate(1);
        child.layers[0].id = "affine-nested-child-solid".into();
        child.layers[0].visible = true;
        child.layers[0].kind = "solid".into();
        child.layers[0].size = [4.0, 4.0];
        child.layers[0].position = [0.0, 0.0];
        child.layers[0].color_linear = [0.0, 1.0, 0.0, 1.0];
        child.layers[0].opacity = 1.0;
        child.layers[0].tracks.clear();
        child.layers[0].effects.clear();
        child.layers[0].masks.clear();
        child.layer_order = vec!["affine-nested-child-solid".into()];
        doc.compositions.push(child);
        crate::editor::feature(&mut doc, "composition-instances.v1");
        let (_, crate::session::Command::ReplaceDocument { document }) =
            editor::instance_at(&doc, "affine-nested-child", 0)?
        else {
            unreachable!()
        };
        doc = document;
        let instance = doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.source.as_deref() == Some("affine-nested-child"))
            .expect("created nested instance");
        let instance_id = instance.id.clone();
        instance.color_linear = [1.0, 0.0, 1.0, 1.0];
        // Older valid documents may carry the instance source on a `solid`
        // layer. The source identity must win over the layer-kind shortcut.
        instance.kind = "solid".into();
        doc.validate()?;

        reset_affine_blend_route_layers();
        let frame = at_time_gpu_cancelable(&doc, Time::new(0, 1)?, &|| false)?;
        assert_eq!((frame.width(), frame.height()), (4, 4));
        let pixels = frame.readback_image()?;
        assert!(
            pixels.pixels[0][0] < 0.01
                && pixels.pixels[0][1] > 0.99
                && pixels.pixels[0][2] < 0.01
                && pixels.pixels[0][3] > 0.99,
            "nested child green output must differ from the parent's magenta authored color: {:?}",
            pixels.pixels[0]
        );
        let routed = take_affine_blend_route_layers();
        assert!(
            !routed.contains(&instance_id),
            "nested composition instance was incorrectly flattened: {routed:?}"
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires host Metal GPU; proves eligible production solid and image sources enter the fused renderer route"]
    fn native_affine_blend_routes_simple_solid_and_image_sources() -> crate::Result<()> {
        let _lock = GPU_TEST_LOCK.lock().unwrap();
        let _context = crate::gpu_context::shared().expect("host GPU");
        let time = Time::new(0, 1)?;

        let mut solid_doc = editor::blank();
        solid_doc.composition_mut().width = 4;
        solid_doc.composition_mut().height = 4;
        let solid_id = solid_doc.composition().layers[0].id.clone();
        solid_doc.composition_mut().layers[0].color_linear = [0.2, 0.7, 0.1, 1.0];
        reset_affine_blend_route_layers();
        let solid = at_time_gpu_cancelable(&solid_doc, time, &|| false)?;
        assert_eq!(take_affine_blend_route_layers(), vec![solid_id]);
        assert!(solid.readback_image()?.pixels[0][3] > 0.99);

        let temp = temp_directory("affine-image-route");
        let source_path = temp.0.join("source.png");
        image::save_buffer(
            &source_path,
            &[40, 180, 220, 255].repeat(4),
            2,
            2,
            image::ColorType::Rgba8,
        )
        .expect("write image source");
        let asset = crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            id: "affine-image-source".into(),
            name: "Affine image source".into(),
            kind: "image".into(),
            size: [2.0, 2.0],
            path: Some(source_path.display().to_string()),
            color_linear: [1.0; 4],
            duration: None,
            shape: None,
        };
        let image_doc = project_for_asset(asset, 4, 4);
        let image_id = image_doc.composition().layers[0].id.clone();
        reset_affine_blend_route_layers();
        let raster = at_time_gpu_cancelable(&image_doc, time, &|| false)?;
        assert_eq!(take_affine_blend_route_layers(), vec![image_id]);
        assert!(raster.readback_image()?.pixels[0][3] > 0.99);
        Ok(())
    }

    #[test]
    #[ignore = "requires host Metal GPU; verifies stored Roto attachment bypasses simple affine fusion"]
    fn native_affine_blend_preserves_legacy_stored_roto_attachment() -> crate::Result<()> {
        let _lock = GPU_TEST_LOCK.lock().unwrap();
        let _context = crate::gpu_context::shared().expect("host GPU");
        let temp = temp_directory("stored-roto-affine");
        let source_path = temp.0.join("source.png");
        image::save_buffer(
            &source_path,
            &[220, 90, 30, 255].repeat(16),
            4,
            4,
            image::ColorType::Rgba8,
        )
        .expect("write raster source");
        let alpha_path = temp.0.join("alpha.png");
        let segmentation_path = temp.0.join("segmentation.png");
        let alpha: image::ImageBuffer<image::Luma<u16>, Vec<u16>> =
            image::ImageBuffer::from_fn(4, 4, |x, _| {
                image::Luma([[0u16, 16_384, 32_768, 65_535][x as usize]])
            });
        alpha
            .save(&alpha_path)
            .expect("write nonuniform Roto alpha");
        alpha
            .save(&segmentation_path)
            .expect("write Roto segmentation");
        let asset = crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            id: "stored-roto-source".into(),
            name: "Stored Roto source".into(),
            kind: "image".into(),
            size: [4.0, 4.0],
            path: Some(source_path.display().to_string()),
            color_linear: [1.0; 4],
            duration: None,
            shape: None,
        };
        let mut doc = project_for_asset(asset, 4, 4);
        let layer_id = doc.composition().layers[0].id.clone();
        for (id, path) in [
            ("stored-roto-alpha", &alpha_path),
            ("stored-roto-segmentation", &segmentation_path),
        ] {
            doc.assets.push(crate::document::ProjectItem {
                path_geometry: None,
                primitive: None,
                id: id.into(),
                name: id.into(),
                kind: "image".into(),
                size: [4.0, 4.0],
                path: Some(path.display().to_string()),
                color_linear: [1.0; 4],
                duration: None,
                shape: None,
            });
        }
        let mut object = crate::roto::new(&doc, &layer_id, 0)?;
        object.enabled = true;
        object.first = 0;
        object.last = 0;
        let time = Time::new(0, 1)?;
        let (_, identity) = crate::media::analysis_frame(&doc.assets[0], time)?;
        object.frames.push(crate::roto::Frame {
            frame: 0,
            identity,
            alpha: "stored-roto-alpha".into(),
            segmentation: "stored-roto-segmentation".into(),
            alpha_hash: crate::roto::hash(&alpha_path)?,
            segmentation_hash: crate::roto::hash(&segmentation_path)?,
            size: [4, 4],
            revision: object.revision,
            frozen: false,
            absent: false,
        });
        doc.extensions.insert(
            crate::roto::EXT.into(),
            serde_json::to_value([object]).expect("serialize stored Roto object"),
        );
        crate::editor::feature(&mut doc, "roto-brush.v1");
        // Deliberately do not call roto::store: legacy documents can retain a
        // Roto object without the migrated effect node on the layer.
        assert!(doc.composition().layers[0]
            .effects
            .iter()
            .all(|effect| effect.kind != "roto_brush"));
        assert!(crate::roto::attached(&doc, &doc.composition().layers[0]));
        doc.validate()?;

        reset_affine_blend_route_layers();
        let frame = at_time_gpu_cancelable(&doc, time, &|| false)?;
        assert_eq!((frame.width(), frame.height()), (4, 4));
        let pixels = frame.readback_image()?;
        for (x, expected_alpha) in [0.0f32, 16_384.0 / 65_535.0, 32_768.0 / 65_535.0, 1.0]
            .into_iter()
            .enumerate()
        {
            let pixel = pixels.pixels[x];
            assert!(
                (pixel[3] - expected_alpha).abs() < 0.015,
                "stored Roto alpha at ({x},0) should remain matte-aware: {:?} != {expected_alpha}",
                pixel
            );
        }
        assert!(
            take_affine_blend_route_layers().is_empty(),
            "stored Roto source must remain on the generic matte-aware renderer"
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU; matched fused/unfused HD/UHD production route profile"]
    fn native_affine_blend_route_profile() -> crate::Result<()> {
        use std::time::Instant;
        let _lock = GPU_TEST_LOCK.lock().unwrap();
        let _context = crate::gpu_context::shared().expect("host GPU");
        let route = std::env::var("AFS_AFFINE_BENCH_ROUTE").unwrap_or_else(|_| "fused".into());
        assert!(route == "fused" || route == "legacy");
        for (name, width, height) in [("HD", 1920u32, 1080u32), ("UHD", 3840u32, 2160u32)] {
            let mut doc = editor::blank();
            doc.composition_mut().width = width;
            doc.composition_mut().height = height;
            crate::editor::feature(&mut doc, "gpu-large-canvas.v1");
            let layer = &mut doc.composition_mut().layers[0];
            layer.position = [0.0, 0.0];
            layer.size = [f64::from(width), f64::from(height)];
            layer.color_linear = [0.37, 0.19, 0.71, 0.63];
            layer.opacity = 0.81;
            doc.validate()?;
            let render_once = || -> crate::Result<(f64, [f32; 4], u64)> {
                reset_affine_blend_route_layers();
                reset_cpu_pixel_path_counters();
                crate::media::reset_cpu_image_raster_pixel_counters();
                crate::gpu_compositor::reset_canvas_zero_upload_bytes_avoided();
                let start = Instant::now();
                let frame = at_time_gpu_cancelable(&doc, Time::new(0, 1)?, &|| false)?;
                let avoided_clear_bytes =
                    crate::gpu_compositor::take_canvas_zero_upload_bytes_avoided();
                assert_eq!(
                    avoided_clear_bytes,
                    u64::from(width) * u64::from(height) * 16
                );
                let routed = take_affine_blend_route_layers();
                assert_eq!(
                    routed,
                    if route == "fused" {
                        vec![doc.composition().layers[0].id.clone()]
                    } else {
                        Vec::new()
                    }
                );
                assert_eq!(cpu_pixel_path_counters(), CpuPixelPathCounters::default());
                assert_eq!(
                    crate::media::cpu_image_raster_pixel_counters(),
                    crate::media::CpuImageRasterPixelCounters::default()
                );
                let pixels = frame.readback_image()?;
                Ok((
                    start.elapsed().as_secs_f64() * 1000.0,
                    pixels.pixels[0],
                    avoided_clear_bytes,
                ))
            };
            let (cold_ms, cold_pixel, cold_avoided_bytes) = render_once()?;
            let mut warm_ms = Vec::new();
            let mut warm_pixel = cold_pixel;
            for _ in 0..5 {
                let (elapsed, pixel, avoided_bytes) = render_once()?;
                assert_eq!(avoided_bytes, cold_avoided_bytes);
                warm_ms.push(elapsed);
                warm_pixel = pixel;
                assert_eq!(pixel, cold_pixel);
            }
            warm_ms.sort_by(f64::total_cmp);
            println!(
                "AFFINE_BENCH route={route} extent={name} size={width}x{height} avoided_host_clear_upload_bytes={cold_avoided_bytes} cold_render_plus_readback_ms={cold_ms:.3} warm5_ms={warm_ms:?} warm_median_ms={:.3} pixel00={:?}",
                warm_ms[2], warm_pixel
            );
        }
        Ok(())
    }
}

#[cfg(afs_scene_stage_diagnostic)]
pub fn scene_stage_diagnostic_cpu(){crate::scene_stage_cache::diagnostic_cpu();}
#[cfg(afs_scene_stage_diagnostic)]
pub fn scene_stage_diagnostic_gpu(){crate::scene_stage_cache::diagnostic_gpu();}


#[cfg(test)]
mod region_generated_source_guard_tests {
    #[test]
    fn valid_audio_and_nested_sources_do_not_enter_exact_density_or_gradient_roi(){
        let mut doc=crate::editor::blank();
        let c=doc.composition_mut();c.width=128;c.height=96;
        let mut layer=crate::creative::solid("roi-source-guard".into(),"ROI source guard".into(),[128.,96.],[0.,0.],[0.;4],None);
        layer.effects=vec![crate::effects::new_effect("density3d")];
        c.layer_order.push(layer.id.clone());c.layers.push(layer);
        for f in ["image-effects.v1","color-effects.v1",crate::volume_graph::FEATURE,"project-items.v1","media-sources.v1","transform-2d.v1"]{crate::editor::feature(&mut doc,f);}
        let mut nested=doc.composition().clone();nested.id="roi-nested-source".into();nested.layers.clear();nested.layer_order.clear();
        doc.compositions.push(nested);crate::editor::feature(&mut doc,"composition-instances.v1");
        doc.assets.push(crate::document::ProjectItem{id:"roi-audio-source".into(),name:"Audio".into(),kind:"audio".into(),color_linear:[0.;4],path:Some("/tmp/cpu-only-nonexistent.wav".into()),duration:Some(1.),size:[1.,1.],shape:None,primitive:None,path_geometry:None});
        for source in ["roi-audio-source","roi-nested-source"]{
            let l=doc.composition_mut().layers.iter_mut().find(|l|l.id=="roi-source-guard").unwrap();
            l.source=Some(source.into());l.effects=vec![crate::effects::new_effect("density3d")];
            doc.validate().unwrap();
            let l=doc.composition().layers.iter().find(|l|l.id=="roi-source-guard").unwrap();
            assert!(!super::region_density_layer(&doc,l));
            let l=doc.composition_mut().layers.iter_mut().find(|l|l.id=="roi-source-guard").unwrap();
            l.effects=vec![crate::effects::new_effect("gradient")];
            doc.validate().unwrap();
            let l=doc.composition().layers.iter().find(|l|l.id=="roi-source-guard").unwrap();
            assert!(!super::region_gradient_layer(&doc,l));
        }
    }
}
