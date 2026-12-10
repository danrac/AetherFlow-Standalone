use aetherflow_headless::{
    document::{Effect, Time},
    effects, gpu_context, gpu_effects,
    gpu_frame::GpuFrame,
    plugin_api::{self, MANIFEST_FILE},
    render::{Image, ImageRole},
};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const OLD_MANIFEST: &[u8] = include_bytes!(
    "fixtures/turbulence_sync_prechange/external-builtin-turbulence/aetherflow-effect.json"
);
const OLD_SHADER: &[u8] = include_bytes!(
    "fixtures/turbulence_sync_prechange/external-builtin-turbulence/turbulence_noise.wgsl"
);
const CANDIDATE_MANIFEST: &[u8] =
    include_bytes!("../examples/plugins/external-builtin-turbulence/aetherflow-effect.json");
const CANDIDATE_SHADER: &[u8] =
    include_bytes!("../examples/plugins/external-builtin-turbulence/turbulence_noise.wgsl");
const BLUR_ID: &str = "com.aetherflow.builtin.blur";
const BLUR_MANIFEST: &[u8] =
    include_bytes!("../examples/plugins/external-builtin-blur/aetherflow-effect.json");
const BLUR_SHADER: &[u8] = include_bytes!("../examples/plugins/external-builtin-blur/blur.wgsl");

const OLD_MANIFEST_SHA256: &str =
    "9a4c0e85b926e64e674a2efc5d63010ea03fb8d651b009481b60b7570f059fbe";
const OLD_SHADER_SHA256: &str = "4102916885ef694ef5817692a3055b8487ab8f6ed3c2ce41e20955887f8cc832";
const CANDIDATE_MANIFEST_SHA256: &str =
    "b70e36d801818340858781dcc0b22d17e59a3f0cb57ac41e2d3f7ff1e0b0e470";
const CANDIDATE_SHADER_SHA256: &str =
    "7cd929b40fcac373c58083e678a3b93f537b3e36090d7e2b347513b377614005";

const MEASURES_PER_BLOCK: usize = 5;
const WARMUPS_PER_BLOCK: usize = 3;
const MEASURES_PER_ROUTE: usize = 10;
const PIXEL_TOLERANCE: f32 = 2.0e-6;

struct PackageRegistry {
    root: PathBuf,
    empty: PathBuf,
    package: PathBuf,
}

impl PackageRegistry {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock before UNIX epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "aetherflow-turbulence-bench-{}-{nonce}",
            std::process::id()
        ));
        let empty = root.join("empty");
        let package = root.join("package-0");
        fs::create_dir_all(&empty).expect("create empty plugin directory");
        fs::create_dir_all(&package).expect("create isolated package directory");
        Self {
            root,
            empty,
            package,
        }
    }

    fn enable_blur_for_chain_control(&self) {
        let manifest_value: serde_json::Value =
            serde_json::from_slice(BLUR_MANIFEST).expect("parse exact blur manifest");
        assert_eq!(manifest_value["id"].as_str(), Some(BLUR_ID));
        assert_eq!(
            manifest_value["gpu"]["passes"].as_array().map(Vec::len),
            Some(2),
            "chain control needs the shipped two-pass blur"
        );
        let shader_path = manifest_value["gpu"]["shaderPath"]
            .as_str()
            .expect("blur shader path");
        assert_eq!(shader_path, "blur.wgsl");
        let package = self.root.join("package-blur");
        fs::create_dir_all(&package).expect("create exact blur package directory");
        fs::write(package.join(MANIFEST_FILE), BLUR_MANIFEST).expect("write exact blur manifest");
        fs::write(package.join(shader_path), BLUR_SHADER).expect("write exact blur shader");
        let enabled = BTreeSet::from([
            "com.aetherflow.builtin.turbulence-noise".to_owned(),
            BLUR_ID.to_owned(),
        ]);
        let plugins = plugin_api::configure_external_effects(&self.root, enabled)
            .expect("configure turbulence and blur packages for chain control");
        let ids: BTreeSet<_> = plugins
            .iter()
            .map(|plugin| plugin.manifest.id.as_str())
            .collect();
        assert_eq!(
            ids,
            BTreeSet::from([BLUR_ID, "com.aetherflow.builtin.turbulence-noise"])
        );
        let blur = plugins
            .iter()
            .find(|plugin| plugin.manifest.id == BLUR_ID)
            .expect("registered exact blur package");
        assert_eq!(
            plugin_api::load_gpu_effect_shader(blur)
                .expect("load exact blur shader")
                .as_bytes(),
            BLUR_SHADER
        );
        let turbulence = plugins
            .iter()
            .find(|plugin| plugin.manifest.id == "com.aetherflow.builtin.turbulence-noise")
            .expect("registered exact turbulence package");
        assert_eq!(
            plugin_api::load_gpu_effect_shader(turbulence)
                .expect("reload exact turbulence shader")
                .as_bytes(),
            CANDIDATE_SHADER
        );
    }

    fn enable(&self, manifest: &[u8], shader: &[u8], expected_passes: &[&str]) {
        let manifest_value: serde_json::Value =
            serde_json::from_slice(manifest).expect("parse benchmark manifest");
        assert_eq!(
            manifest_value["id"].as_str(),
            Some("com.aetherflow.builtin.turbulence-noise")
        );
        let actual_passes = manifest_value["gpu"]["passes"]
            .as_array()
            .expect("manifest GPU pass list");
        assert_eq!(
            actual_passes
                .iter()
                .map(|pass| pass.as_str().expect("pass name"))
                .collect::<Vec<_>>(),
            expected_passes,
            "benchmark route must match the exact package pass declaration"
        );
        let shader_path = manifest_value["gpu"]["shaderPath"]
            .as_str()
            .expect("manifest shaderPath");
        let shader_path = Path::new(shader_path);
        assert!(!shader_path.is_absolute());
        assert!(!shader_path.components().any(|part| {
            matches!(
                part,
                std::path::Component::ParentDir | std::path::Component::RootDir
            )
        }));
        fs::write(self.package.join(MANIFEST_FILE), manifest).expect("write exact manifest");
        let shader_file = self.package.join(shader_path);
        fs::create_dir_all(shader_file.parent().unwrap()).expect("create shader directory");
        fs::write(shader_file, shader).expect("write exact shader");
        let enabled = BTreeSet::from(["com.aetherflow.builtin.turbulence-noise".to_owned()]);
        let plugins = plugin_api::configure_external_effects(&self.root, enabled)
            .expect("configure isolated benchmark plugin");
        assert_eq!(plugins.len(), 1);
        assert_eq!(
            plugins[0].manifest.id,
            "com.aetherflow.builtin.turbulence-noise"
        );
        let loaded =
            plugin_api::load_gpu_effect_shader(&plugins[0]).expect("load benchmark shader");
        assert_eq!(
            loaded.as_bytes(),
            shader,
            "registry loaded exact benchmark shader bytes"
        );
    }
}

impl Drop for PackageRegistry {
    fn drop(&mut self) {
        let _ = plugin_api::configure_external_effects(&self.empty, BTreeSet::new());
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
struct Workload {
    label: &'static str,
    width: u32,
    height: u32,
    octaves: f64,
    lacunarity: f64,
    persistence: f64,
    scale: f64,
    expected_candidate_passes: u32,
}

#[derive(Clone, Copy, Debug, Serialize)]
struct ResourceSample {
    tracked_current_bytes: u64,
    tracked_peak_bytes: u64,
    transient_current_bytes: u64,
    transient_peak_bytes: u64,
    transient_reservations: usize,
}

impl From<gpu_context::GpuResourceUsage> for ResourceSample {
    fn from(value: gpu_context::GpuResourceUsage) -> Self {
        Self {
            tracked_current_bytes: value.tracked_textures.current_bytes,
            tracked_peak_bytes: value.tracked_textures.peak_bytes,
            transient_current_bytes: value.transient_reservations.current_bytes,
            transient_peak_bytes: value.transient_reservations.peak_bytes,
            transient_reservations: value.transient_reservations.reservation_count,
        }
    }
}

#[derive(Serialize)]
struct DiffSample {
    pixel_count: usize,
    channel_count: usize,
    max_abs: f32,
    mean_abs: f64,
    channels_over_2e_6: usize,
    nonfinite_channels: usize,
    alpha_max_abs: f32,
    channel_max_abs: [f32; 4],
    channels_over_2e_6_by_channel: [usize; 4],
    worst_pixel_index: usize,
    worst_pixel_xy: [usize; 2],
    worst_channel: usize,
}

#[derive(Serialize)]
struct Trial {
    route: &'static str,
    sample_kind: &'static str,
    order_index: usize,
    block_index: usize,
    effect_passes: u32,
    queue_submit_to_completion_ms: f64,
    readback_ms: f64,
    total_gpu_completion_plus_readback_ms: f64,
    output_fnv1a64: String,
    diff_vs_old_one_pass: Option<DiffSample>,
    usage_before: ResourceSample,
    usage_while_output_live: ResourceSample,
    usage_after_output_drop: ResourceSample,
    report_completion_waited: bool,
    report_upload_bytes: u64,
    report_readback_bytes: u64,
    reported_effects: Vec<String>,
    adapter: String,
}

#[derive(Serialize)]
struct WorkloadResult {
    workload: Workload,
    input_fnv1a64: String,
    gpu_input_before_fnv1a64: String,
    gpu_input_after_fnv1a64: String,
    gpu_input_unchanged: bool,
    expected_old_passes: u32,
    trials: Vec<Trial>,
    route_counts: RouteCounts,
    correctness: CorrectnessSummary,
    timing_summary: Vec<TimingSummary>,
}

#[derive(Serialize)]
struct TimingSummary {
    route: &'static str,
    measured_count: usize,
    queue_completion_median_ms: f64,
    queue_completion_max_ms: f64,
    readback_median_ms: f64,
    end_to_end_median_ms: f64,
}

#[derive(Default, Serialize)]
struct RouteCounts {
    baseline_warmup_one_pass: usize,
    candidate_warmup_one_pass: usize,
    candidate_warmup_two_pass: usize,
    candidate_warmup_other: usize,
    baseline_measured_one_pass: usize,
    candidate_measured_one_pass: usize,
    candidate_measured_two_pass: usize,
    candidate_measured_other: usize,
}

#[derive(Default, Serialize)]
struct CorrectnessSummary {
    baseline_repeat_samples: usize,
    baseline_repeats_stable_within_2e_6: bool,
    compared_candidate_samples: usize,
    max_abs: f32,
    mean_abs_max_sample: f64,
    channels_over_2e_6: usize,
    nonfinite_channels: usize,
    all_candidate_pass_counts_match: bool,
    all_pixel_diffs_within_2e_6: bool,
}

fn image(width: u32, height: u32) -> Image {
    let pixels = (0..height)
        .flat_map(|y| {
            (0..width).map(move |x| {
                let alpha = [0.0_f32, 0.2, 0.55, 1.0][((x + 2 * y) % 4) as usize];
                let red = 0.1 + (x % 29) as f32 * 0.075;
                let green = 0.05 + (y % 23) as f32 * 0.12;
                let blue = 0.3 + ((x + y) % 31) as f32 * 0.09;
                [red * alpha, green * alpha, blue * alpha, alpha]
            })
        })
        .collect();
    Image {
        role: ImageRole::Color,
        width,
        height,
        time: Time::new(7, 24).expect("valid fixture time"),
        pixels,
    }
}

fn effect(workload: Workload) -> Effect {
    let mut effect = effects::default_effect("turbulence_noise");
    effect.amount = 0.73;
    for (name, value) in [
        ("scale", workload.scale),
        ("speed", 0.37),
        ("seed", 37.0),
        ("offset_x", -31.5),
        ("offset_y", 18.25),
        ("rotation", 37.0),
        ("phase", -0.4),
        ("octaves", workload.octaves),
        ("lacunarity", workload.lacunarity),
        ("persistence", workload.persistence),
    ] {
        effect.params.insert(name.to_owned(), value);
    }
    effect
}

fn hash_pixels(pixels: &[[f32; 4]]) -> String {
    let mut hash = 0xcbf29ce484222325_u64;
    for value in pixels.iter().flatten() {
        for byte in value.to_bits().to_le_bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    format!("fnv1a64:{hash:016x}")
}

fn compare(actual: &[[f32; 4]], baseline: &[[f32; 4]], width: usize) -> DiffSample {
    assert_eq!(actual.len(), baseline.len());
    let mut max_abs = 0.0_f32;
    let mut total = 0.0_f64;
    let mut finite_channels = 0_usize;
    let mut over = 0;
    let mut nonfinite = 0;
    let mut alpha_max_abs = 0.0_f32;
    let mut channel_max_abs = [0.0_f32; 4];
    let mut channels_over_2e_6_by_channel = [0_usize; 4];
    let mut worst_pixel_index = 0;
    let mut worst_channel = 0;
    for (pixel_index, (a, b)) in actual.iter().zip(baseline).enumerate() {
        for channel in 0..4 {
            if !a[channel].is_finite() || !b[channel].is_finite() {
                nonfinite += 1;
                continue;
            }
            let difference = (a[channel] - b[channel]).abs();
            finite_channels += 1;
            if difference > max_abs {
                max_abs = difference;
                worst_pixel_index = pixel_index;
                worst_channel = channel;
            }
            channel_max_abs[channel] = channel_max_abs[channel].max(difference);
            total += difference as f64;
            let exceeds = difference > PIXEL_TOLERANCE;
            over += usize::from(exceeds);
            channels_over_2e_6_by_channel[channel] += usize::from(exceeds);
            if channel == 3 {
                alpha_max_abs = alpha_max_abs.max(difference);
            }
        }
    }
    assert!(width > 0, "nonempty image width");
    DiffSample {
        pixel_count: actual.len(),
        channel_count: actual.len() * 4,
        max_abs,
        mean_abs: total / finite_channels.max(1) as f64,
        channels_over_2e_6: over,
        nonfinite_channels: nonfinite,
        alpha_max_abs,
        channel_max_abs,
        channels_over_2e_6_by_channel,
        worst_pixel_index,
        worst_pixel_xy: [worst_pixel_index % width, worst_pixel_index / width],
        worst_channel,
    }
}

// Independent f64 seeded-fBm oracle, matching the mathematical construction
// used by turbulence_noise_controls rather than evaluating the WGSL source.
fn reference_hash(x: i64, y: i64, seed: u64) -> f64 {
    let mut value = (x as u64).wrapping_mul(0x9e3779b97f4a7c15)
        ^ (y as u64).wrapping_mul(0xbf58476d1ce4e5b9)
        ^ seed;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    let mantissa = (value ^ (value >> 31)) >> 11;
    mantissa as f64 / (1_u64 << 53) as f64
}

fn reference_noise(x: f64, y: f64, seed: u64) -> f64 {
    let (ix, iy) = (x.floor() as i64, y.floor() as i64);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let smooth = |value: f64| value * value * (3.0 - 2.0 * value);
    let (sx, sy) = (smooth(fx), smooth(fy));
    let top = reference_hash(ix, iy, seed) * (1.0 - sx) + reference_hash(ix + 1, iy, seed) * sx;
    let bottom =
        reference_hash(ix, iy + 1, seed) * (1.0 - sx) + reference_hash(ix + 1, iy + 1, seed) * sx;
    top * (1.0 - sy) + bottom * sy
}

fn reference_fbm(
    x: f64,
    y: f64,
    seed: u64,
    octaves: usize,
    lacunarity: f64,
    persistence: f64,
) -> f64 {
    let (mut frequency, mut amplitude) = (1.0, 1.0);
    let (mut sum, mut normalization) = (0.0, 0.0);
    for octave in 0..octaves {
        sum += reference_noise(
            x * frequency,
            y * frequency,
            seed.wrapping_add(octave as u64),
        ) * amplitude;
        normalization += amplitude;
        frequency *= lacunarity;
        amplitude *= persistence;
    }
    sum / normalization
}

fn independent_f64_expected_octaves(
    source: &Image,
    effect: &Effect,
    x: u32,
    y: u32,
    octaves: usize,
) -> (Vec<[f64; 2]>, [f32; 4]) {
    let scale = effects::parameter(effect, "scale").max(1.0) as f64;
    let offset_x = effects::parameter(effect, "offset_x") as f64;
    let offset_y = effects::parameter(effect, "offset_y") as f64;
    let speed = effects::parameter(effect, "speed") as f64;
    let phase = effects::parameter(effect, "phase") as f64;
    let rotation = effects::parameter(effect, "rotation").to_radians();
    let (sine, cosine) = rotation.sin_cos();
    let width = source.width as f64;
    let height = source.height as f64;
    let dx = x as f64 - width * 0.5;
    let dy = y as f64 - height * 0.5;
    let nx = (dx * cosine - dy * sine + width * 0.5 + offset_x) / scale
        + source.time.seconds() * speed
        + phase;
    let ny = (dx * sine + dy * cosine + height * 0.5 + offset_y) / scale;
    let mut lattice = Vec::with_capacity(octaves);
    let mut frequency = 1.0;
    for _ in 0..octaves {
        lattice.push([nx * frequency, ny * frequency]);
        frequency *= effects::parameter(effect, "lacunarity") as f64;
    }
    let generated = reference_fbm(
        nx,
        ny,
        effects::parameter(effect, "seed") as u64,
        octaves,
        effects::parameter(effect, "lacunarity") as f64,
        effects::parameter(effect, "persistence") as f64,
    ) as f32;
    let source_pixel = source.pixels[(y * source.width + x) as usize];
    let amount = effect.amount as f32;
    let mut expected = source_pixel;
    for channel in 0..3 {
        expected[channel] =
            source_pixel[channel] * (1.0 - amount) + generated * source_pixel[3] * amount;
    }
    (lattice, expected)
}

fn independent_f64_expected(
    source: &Image,
    effect: &Effect,
    x: u32,
    y: u32,
) -> (Vec<[f64; 2]>, [f32; 4]) {
    independent_f64_expected_octaves(source, effect, x, y, 4)
}

// Full-frame independent mathematical oracle. This follows the existing CPU
// precision boundary after the independently evaluated f64 turbulence mix.
#[derive(Clone, Copy)]
struct IndependentF64Controls {
    scale: f64,
    offset_x: f64,
    offset_y: f64,
    speed: f64,
    phase: f64,
    sine: f64,
    cosine: f64,
    seed: u64,
    lacunarity: f64,
    persistence: f64,
    amount: f32,
}

impl IndependentF64Controls {
    fn new(effect: &Effect) -> Self {
        assert_eq!(
            effects::parameter(effect, "octaves"),
            4.0,
            "oracle supports this four-octave fixture"
        );
        let (sine, cosine) = effects::parameter(effect, "rotation")
            .to_radians()
            .sin_cos();
        Self {
            scale: effects::parameter(effect, "scale").max(1.0),
            offset_x: effects::parameter(effect, "offset_x"),
            offset_y: effects::parameter(effect, "offset_y"),
            speed: effects::parameter(effect, "speed"),
            phase: effects::parameter(effect, "phase"),
            sine,
            cosine,
            seed: effects::parameter(effect, "seed") as u64,
            lacunarity: effects::parameter(effect, "lacunarity"),
            persistence: effects::parameter(effect, "persistence"),
            amount: effect.amount as f32,
        }
    }
}

fn independent_f64_pixel_expected(
    source: &Image,
    controls: IndependentF64Controls,
    x: u32,
    y: u32,
) -> [f32; 4] {
    let width = source.width as f64;
    let height = source.height as f64;
    let dx = x as f64 - width * 0.5;
    let dy = y as f64 - height * 0.5;
    let nx = (dx * controls.cosine - dy * controls.sine + width * 0.5 + controls.offset_x)
        / controls.scale
        + source.time.seconds() * controls.speed
        + controls.phase;
    let ny = (dx * controls.sine + dy * controls.cosine + height * 0.5 + controls.offset_y)
        / controls.scale;
    let generated = reference_fbm(
        nx,
        ny,
        controls.seed,
        4,
        controls.lacunarity,
        controls.persistence,
    ) as f32;
    let source_pixel = source.pixels[(y * source.width + x) as usize];
    let mut expected = source_pixel;
    for channel in 0..3 {
        expected[channel] = source_pixel[channel] * (1.0 - controls.amount)
            + generated * source_pixel[3] * controls.amount;
    }
    expected
}

fn independent_frame_expected(source: &Image, effect: &Effect, depth: u32) -> Vec<[f32; 4]> {
    let mut document = aetherflow_headless::editor::blank();
    aetherflow_headless::precision::set(&mut document, depth)
        .expect("valid oracle working precision");
    let controls = IndependentF64Controls::new(effect);
    let mut pixels = Vec::with_capacity(source.pixels.len());
    for y in 0..source.height {
        for x in 0..source.width {
            let mut pixel = independent_f64_pixel_expected(source, controls, x, y);
            aetherflow_headless::precision::pixel(&document, &mut pixel);
            pixels.push(pixel);
        }
    }
    pixels
}

fn exact_pixel_bit_mismatches(actual: &[[f32; 4]], expected: &[[f32; 4]]) -> usize {
    assert_eq!(actual.len(), expected.len());
    actual
        .iter()
        .flatten()
        .zip(expected.iter().flatten())
        .filter(|(actual, expected)| actual.to_bits() != expected.to_bits())
        .count()
}

fn sampled_f64_comparison(
    source: &Image,
    effect: &Effect,
    direct: &[[f32; 4]],
    cached: &[[f32; 4]],
) -> serde_json::Value {
    assert!(
        (reference_fbm(0.123, 1.75, 37, 4, 2.0, 0.5) - 0.525_753_978_150_473_8).abs() < 1e-15,
        "independent f64 seeded-fBm oracle must retain its checked golden sample"
    );
    let coordinates = [
        ("top_left_near_corner", 1_u32, 0_u32),
        ("top_right_near_corner", source.width - 2, 0),
        ("bottom_left_near_corner", 1, source.height - 1),
        ("bottom_right", source.width - 1, source.height - 1),
        ("center", source.width / 2 + 1, source.height / 2),
        ("top_edge_midpoint", source.width / 2 + 1, 0),
        (
            "bottom_edge_midpoint",
            source.width / 2 + 1,
            source.height - 1,
        ),
        ("left_edge_midpoint", 0, source.height / 2 + 1),
        ("right_edge_midpoint", source.width - 2, source.height / 2),
        (
            "upper_left_interior",
            source.width / 4 + 1,
            source.height / 4,
        ),
        (
            "upper_right_interior",
            source.width * 3 / 4 + 1,
            source.height / 4,
        ),
        (
            "lower_left_interior",
            source.width / 4 + 1,
            source.height * 3 / 4,
        ),
        (
            "lower_right_interior",
            source.width * 3 / 4 + 1,
            source.height * 3 / 4,
        ),
    ];
    let mut all_within_existing_tolerance = true;
    let samples: Vec<_> = coordinates
        .into_iter()
        .map(|(label, x, y)| {
            let index = (y * source.width + x) as usize;
            let (lattice, expected) = independent_f64_expected(source, effect, x, y);
            let channel_deltas = |actual: &[f32; 4]| -> [f64; 4] {
                std::array::from_fn(|channel| {
                    (actual[channel] as f64 - expected[channel] as f64).abs()
                })
            };
            let direct_deltas = channel_deltas(&direct[index]);
            let cached_deltas = channel_deltas(&cached[index]);
            let direct_within_tolerance = direct_deltas
                .iter()
                .all(|delta| *delta <= PIXEL_TOLERANCE as f64);
            let cached_within_tolerance = cached_deltas
                .iter()
                .all(|delta| *delta <= PIXEL_TOLERANCE as f64);
            all_within_existing_tolerance &= direct_within_tolerance && cached_within_tolerance;
            serde_json::json!({
                "label": label,
                "xy": [x, y],
                "octave_lattice_xy_f64": lattice,
                "source_rgba": source.pixels[index],
                "f64_expected_rgba": expected,
                "frozen_direct_rgba": direct[index],
                "cached_rgba": cached[index],
                "direct_abs_delta_from_f64": direct_deltas,
                "cached_abs_delta_from_f64": cached_deltas,
                "direct_within_existing_2e_6_tolerance": direct_within_tolerance,
                "cached_within_existing_2e_6_tolerance": cached_within_tolerance,
            })
        })
        .collect();
    serde_json::json!({
        "reference": "independent f64 seeded hash/noise/fBm and f64 rotated coordinates; not shader-translated",
        "sample_count": samples.len(),
        "both_routes_within_existing_tolerance": all_within_existing_tolerance,
        "samples": samples,
    })
}

fn resource(context: &gpu_context::GpuContext) -> ResourceSample {
    context
        .gpu_resource_usage()
        .expect("GPU resource counters")
        .into()
}

fn run_one(
    input: &GpuFrame,
    effect: &Effect,
    route: &'static str,
    sample_kind: &'static str,
    order_index: usize,
    block_index: usize,
    baseline: Option<&[[f32; 4]]>,
) -> (Trial, Vec<[f32; 4]>) {
    let context = input.context();
    let usage_before: ResourceSample = context
        .reset_gpu_resource_high_water()
        .expect("reset resource high-water counters")
        .into();
    gpu_effects::clear_reports();
    let started = Instant::now();
    let (output, report) =
        gpu_effects::apply_chain_frame(input, std::slice::from_ref(effect), true, 32, &|| false)
            .expect("apply resident turbulence effect");
    assert!(
        !report.completion_waited,
        "resident dispatch reports submission-only timing"
    );
    assert_eq!(
        report.readback_bytes, 0,
        "resident GPU timing must not include readback"
    );
    output
        .wait_for_gpu_completion()
        .expect("explicit GPU completion");
    let queue_submit_to_completion_ms = started.elapsed().as_secs_f64() * 1000.0;
    let readback_started = Instant::now();
    let pixels = output.readback_image().expect("read output pixels").pixels;
    let readback_ms = readback_started.elapsed().as_secs_f64() * 1000.0;
    let usage_while_output_live = resource(&context);
    drop(output);
    let usage_after_output_drop = resource(&context);
    let diff_vs_old_one_pass = baseline.map(|old| compare(&pixels, old, input.width() as usize));
    let output_fnv1a64 = hash_pixels(&pixels);
    let trial = Trial {
        route,
        sample_kind,
        order_index,
        block_index,
        effect_passes: report.effect_passes,
        queue_submit_to_completion_ms,
        readback_ms,
        total_gpu_completion_plus_readback_ms: queue_submit_to_completion_ms + readback_ms,
        output_fnv1a64,
        diff_vs_old_one_pass,
        usage_before,
        usage_while_output_live,
        usage_after_output_drop,
        report_completion_waited: report.completion_waited,
        report_upload_bytes: report.upload_bytes,
        report_readback_bytes: report.readback_bytes,
        reported_effects: report.effects,
        adapter: report.adapter,
    };
    (trial, pixels)
}

fn multi_pass_predecessor_control() -> serde_json::Value {
    let registry = PackageRegistry::new();
    registry.enable(CANDIDATE_MANIFEST, CANDIDATE_SHADER, &["prepare", "main"]);
    registry.enable_blur_for_chain_control();
    let workload = Workload {
        label: "uhd_chain_control",
        width: 3840,
        height: 2160,
        octaves: 4.0,
        lacunarity: 2.0,
        persistence: 0.5,
        scale: 64.0,
        expected_candidate_passes: 2,
    };
    let source = image(workload.width, workload.height);
    let input = GpuFrame::upload_image(&source, 32, true).expect("upload chain control input");
    let input_before = hash_pixels(&input.readback_image().expect("read chain input").pixels);
    let turbulence = effect(workload);
    let mut blur = effects::default_effect("com.aetherflow.builtin.blur");
    blur.amount = 2.0;

    let (turbulence_frame, turbulence_report) = gpu_effects::apply_chain_frame(
        &input,
        std::slice::from_ref(&turbulence),
        true,
        32,
        &|| false,
    )
    .expect("render turbulence predecessor");
    assert_eq!(turbulence_report.effect_passes, 2);
    turbulence_frame
        .wait_for_gpu_completion()
        .expect("wait for turbulence predecessor");
    let (sequential, blur_report) = gpu_effects::apply_chain_frame(
        &turbulence_frame,
        std::slice::from_ref(&blur),
        true,
        32,
        &|| false,
    )
    .expect("render sequential multi-pass blur");
    assert_eq!(blur_report.effect_passes, 2);
    sequential
        .wait_for_gpu_completion()
        .expect("wait for sequential chain control");
    let expected = sequential
        .readback_image()
        .expect("read sequential result")
        .pixels;

    let chain_effects = [turbulence, blur];
    let (chained, chain_report) =
        gpu_effects::apply_chain_frame(&input, &chain_effects, true, 32, &|| false)
            .expect("render turbulence then multi-pass blur in one chain");
    assert_eq!(chain_report.effect_passes, 4);
    chained
        .wait_for_gpu_completion()
        .expect("wait for chained result");
    let actual = chained
        .readback_image()
        .expect("read chained result")
        .pixels;
    let diff = compare(&actual, &expected, workload.width as usize);
    assert!(diff.max_abs < PIXEL_TOLERANCE && diff.nonfinite_channels == 0);
    let input_after = hash_pixels(&input.readback_image().expect("reread chain input").pixels);
    assert_eq!(
        input_before, input_after,
        "chain must preserve caller input"
    );
    serde_json::json!({
        "fixture": "UHD depth-32 eligible candidate turbulence prepare+main followed by multi-pass blur",
        "sequential_pass_counts": [turbulence_report.effect_passes, blur_report.effect_passes],
        "combined_pass_count": chain_report.effect_passes,
        "input_before_fnv1a64": input_before,
        "input_after_fnv1a64": input_after,
        "input_unchanged": input_before == input_after,
        "chain_vs_sequential_max_abs": diff.max_abs,
        "chain_vs_sequential_mean_abs": diff.mean_abs,
        "channels_over_2e_6": diff.channels_over_2e_6,
        "nonfinite_channels": diff.nonfinite_channels,
    })
}

fn median(values: &mut [f64]) -> f64 {
    assert!(!values.is_empty(), "median requires at least one sample");
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    if values.len().is_multiple_of(2) {
        (values[middle - 1] + values[middle]) * 0.5
    } else {
        values[middle]
    }
}

fn measure_workload(workload: Workload) -> WorkloadResult {
    let registry = PackageRegistry::new();
    let source = image(workload.width, workload.height);
    let input = GpuFrame::upload_image(&source, 32, true).expect("upload deterministic HDR frame");
    let gpu_input_before_fnv1a64 = hash_pixels(
        &input
            .readback_image()
            .expect("read initial GPU input")
            .pixels,
    );
    let configured = effect(workload);
    let context = input.context();
    let mut trials = Vec::new();
    let mut reference: Option<Vec<[f32; 4]>> = None;
    let mut route_counts = RouteCounts::default();
    let mut correctness = CorrectnessSummary {
        baseline_repeats_stable_within_2e_6: true,
        all_candidate_pass_counts_match: true,
        all_pixel_diffs_within_2e_6: true,
        ..CorrectnessSummary::default()
    };

    // Four route-constant blocks form a balanced ABBA order. Each route gets
    // three untimed warmups at the start of each of its two blocks, then five
    // measured samples per block. Registry switching and warmups are outside
    // all measured intervals.
    let blocks = ["old_one_pass", "candidate", "candidate", "old_one_pass"];
    let mut per_route_indices = [0_usize; 2];
    let mut order_index = 0_usize;
    for (block_index, route) in blocks.into_iter().enumerate() {
        let (manifest, shader) = if route == "old_one_pass" {
            (OLD_MANIFEST, OLD_SHADER)
        } else {
            (CANDIDATE_MANIFEST, CANDIDATE_SHADER)
        };
        let expected_passes = if route == "old_one_pass" {
            &["main"][..]
        } else {
            &["prepare", "main"][..]
        };
        registry.enable(manifest, shader, expected_passes);
        let route_index = usize::from(route == "candidate");
        for warm_index in 0..WARMUPS_PER_BLOCK {
            let (trial, _) = run_one(
                &input,
                &configured,
                route,
                "warmup",
                warm_index,
                block_index,
                None,
            );
            if route == "old_one_pass" {
                route_counts.baseline_warmup_one_pass += usize::from(trial.effect_passes == 1);
            } else {
                route_counts.candidate_warmup_one_pass += usize::from(trial.effect_passes == 1);
                route_counts.candidate_warmup_two_pass += usize::from(trial.effect_passes == 2);
                route_counts.candidate_warmup_other +=
                    usize::from(trial.effect_passes != 1 && trial.effect_passes != 2);
            }
        }
        for _ in 0..MEASURES_PER_BLOCK {
            per_route_indices[route_index] += 1;
            let (mut trial, pixels) = run_one(
                &input,
                &configured,
                route,
                "measured",
                order_index,
                block_index,
                reference.as_deref(),
            );
            if route == "old_one_pass" && reference.is_none() {
                reference = Some(pixels);
                // The first old-route sample is the comparison reference.
                trial.diff_vs_old_one_pass = Some(DiffSample {
                    pixel_count: source.pixels.len(),
                    channel_count: source.pixels.len() * 4,
                    max_abs: 0.0,
                    mean_abs: 0.0,
                    channels_over_2e_6: 0,
                    nonfinite_channels: 0,
                    alpha_max_abs: 0.0,
                    channel_max_abs: [0.0; 4],
                    channels_over_2e_6_by_channel: [0; 4],
                    worst_pixel_index: 0,
                    worst_pixel_xy: [0, 0],
                    worst_channel: 0,
                });
            }
            if let Some(diff) = &trial.diff_vs_old_one_pass {
                if route == "candidate" {
                    correctness.compared_candidate_samples += 1;
                    correctness.max_abs = correctness.max_abs.max(diff.max_abs);
                    correctness.mean_abs_max_sample =
                        correctness.mean_abs_max_sample.max(diff.mean_abs);
                    correctness.channels_over_2e_6 += diff.channels_over_2e_6;
                    correctness.nonfinite_channels += diff.nonfinite_channels;
                    correctness.all_candidate_pass_counts_match &=
                        trial.effect_passes == workload.expected_candidate_passes;
                    correctness.all_pixel_diffs_within_2e_6 &=
                        diff.max_abs < PIXEL_TOLERANCE && diff.nonfinite_channels == 0;
                } else if order_index > 0 {
                    correctness.baseline_repeat_samples += 1;
                    correctness.baseline_repeats_stable_within_2e_6 &=
                        diff.max_abs < PIXEL_TOLERANCE && diff.nonfinite_channels == 0;
                }
            }
            if route == "old_one_pass" {
                route_counts.baseline_measured_one_pass += usize::from(trial.effect_passes == 1);
            } else {
                route_counts.candidate_measured_one_pass += usize::from(trial.effect_passes == 1);
                route_counts.candidate_measured_two_pass += usize::from(trial.effect_passes == 2);
                route_counts.candidate_measured_other +=
                    usize::from(trial.effect_passes != 1 && trial.effect_passes != 2);
            }
            trials.push(trial);
            order_index += 1;
        }
    }

    // Check the caller-owned first input remains unchanged after both the direct
    // one-pass and cached two-pass routes. This readback is outside every timed
    // interval and does not contribute to the output measurements.
    let gpu_input_after_fnv1a64 =
        hash_pixels(&input.readback_image().expect("read final GPU input").pixels);
    let gpu_input_unchanged = gpu_input_before_fnv1a64 == gpu_input_after_fnv1a64;
    assert!(
        gpu_input_unchanged,
        "effect routes must leave the first input immutable"
    );
    // Route distributions can be reconstructed from the raw samples. The context
    // baseline is retained as a separate observation and not combined with peaks.
    let _context_after = resource(&context);
    assert_eq!(per_route_indices, [MEASURES_PER_ROUTE; 2]);
    let timing_summary = ["old_one_pass", "candidate"]
        .into_iter()
        .map(|route| {
            let selected: Vec<_> = trials.iter().filter(|trial| trial.route == route).collect();
            let mut queue: Vec<_> = selected
                .iter()
                .map(|trial| trial.queue_submit_to_completion_ms)
                .collect();
            let queue_completion_median_ms = median(&mut queue);
            let queue_completion_max_ms = queue.into_iter().fold(0.0_f64, f64::max);
            let mut readback: Vec<_> = selected.iter().map(|trial| trial.readback_ms).collect();
            let readback_median_ms = median(&mut readback);
            let mut end_to_end: Vec<_> = selected
                .iter()
                .map(|trial| trial.total_gpu_completion_plus_readback_ms)
                .collect();
            let end_to_end_median_ms = median(&mut end_to_end);
            TimingSummary {
                route,
                measured_count: selected.len(),
                queue_completion_median_ms,
                queue_completion_max_ms,
                readback_median_ms,
                end_to_end_median_ms,
            }
        })
        .collect();
    WorkloadResult {
        workload,
        input_fnv1a64: hash_pixels(&source.pixels),
        gpu_input_before_fnv1a64,
        gpu_input_after_fnv1a64,
        gpu_input_unchanged,
        expected_old_passes: 1,
        trials,
        route_counts,
        correctness,
        timing_summary,
    }
}

#[test]
#[ignore = "host GPU control; invoked explicitly with serialized GPU slot"]
fn exact_one_octave_candidate_uses_frozen_one_pass_route() {
    let registry = PackageRegistry::new();
    let workload = Workload {
        label: "one_octave_exact_candidate_direct",
        width: 192,
        height: 128,
        octaves: 1.0,
        lacunarity: 1.0,
        persistence: 0.0,
        scale: 64.0,
        expected_candidate_passes: 1,
    };
    let source = image(workload.width, workload.height);
    let input = GpuFrame::upload_image(&source, 32, true).expect("upload direct-route fixture");
    let input_before = hash_pixels(
        &input
            .readback_image()
            .expect("read direct-route input")
            .pixels,
    );
    let effect = effect(workload);

    registry.enable(OLD_MANIFEST, OLD_SHADER, &["main"]);
    let (old_frame, old_report) =
        gpu_effects::apply_chain_frame(&input, std::slice::from_ref(&effect), true, 32, &|| false)
            .expect("render frozen direct package");
    assert_eq!(old_report.effect_passes, 1);
    old_frame
        .wait_for_gpu_completion()
        .expect("wait for frozen direct package");
    let old_pixels = old_frame
        .readback_image()
        .expect("read frozen direct result")
        .pixels;
    drop(old_frame);

    registry.enable(CANDIDATE_MANIFEST, CANDIDATE_SHADER, &["prepare", "main"]);
    let (candidate_frame, candidate_report) =
        gpu_effects::apply_chain_frame(&input, std::slice::from_ref(&effect), true, 32, &|| false)
            .expect("render exact one-octave candidate");
    assert_eq!(candidate_report.effect_passes, 1);
    candidate_frame
        .wait_for_gpu_completion()
        .expect("wait for one-octave direct candidate");
    let candidate = candidate_frame
        .readback_image()
        .expect("read one-octave candidate result")
        .pixels;
    let diff = compare(&candidate, &old_pixels, workload.width as usize);
    assert!(diff.max_abs <= PIXEL_TOLERANCE);
    assert_eq!(diff.nonfinite_channels, 0);
    assert_eq!(diff.channels_over_2e_6, 0);
    let input_after = hash_pixels(
        &input
            .readback_image()
            .expect("verify direct-route input")
            .pixels,
    );
    assert_eq!(input_before, input_after);
    println!(
        "TURBULENCE_ONE_OCTAVE_DIRECT_JSON={}",
        serde_json::json!({
            "baseline_passes": old_report.effect_passes,
            "candidate_passes": candidate_report.effect_passes,
            "input_unchanged": input_before == input_after,
            "input_fnv1a64": input_before,
            "diff": diff,
        })
    );
}

#[test]
#[ignore = "host GPU control; invoked explicitly with serialized GPU slot"]
fn modified_turbulence_packages_keep_their_submitted_manifest_and_shader() {
    let registry = PackageRegistry::new();
    let workload = Workload {
        label: "modified_package_routing_isolation",
        width: 192,
        height: 128,
        octaves: 4.0,
        lacunarity: 2.0,
        persistence: 0.5,
        scale: 64.0,
        expected_candidate_passes: 2,
    };
    let source = image(workload.width, workload.height);
    let input = GpuFrame::upload_image(&source, 32, true).expect("upload isolation fixture");
    let effect = effect(workload);

    registry.enable(OLD_MANIFEST, OLD_SHADER, &["main"]);
    let (baseline_frame, baseline_report) =
        gpu_effects::apply_chain_frame(&input, std::slice::from_ref(&effect), true, 32, &|| false)
            .expect("render frozen one-pass baseline");
    assert_eq!(baseline_report.effect_passes, 1);
    baseline_frame
        .wait_for_gpu_completion()
        .expect("wait for baseline");
    let baseline = baseline_frame
        .readback_image()
        .expect("read baseline")
        .pixels;
    drop(baseline_frame);

    // A descriptive manifest edit must keep the candidate's submitted two
    // passes. It remains pixel-equivalent to the frozen one-pass oracle.
    let mut modified_manifest: serde_json::Value =
        serde_json::from_slice(CANDIDATE_MANIFEST).expect("parse candidate manifest");
    modified_manifest["description"] =
        "Private isolation control with a descriptive-only change".into();
    let modified_manifest =
        serde_json::to_vec(&modified_manifest).expect("serialize modified candidate manifest");
    registry.enable(&modified_manifest, CANDIDATE_SHADER, &["prepare", "main"]);
    let (manifest_frame, manifest_report) =
        gpu_effects::apply_chain_frame(&input, std::slice::from_ref(&effect), true, 32, &|| false)
            .expect("render candidate with modified manifest");
    assert_eq!(manifest_report.effect_passes, 2);
    manifest_frame
        .wait_for_gpu_completion()
        .expect("wait for modified-manifest candidate");
    let manifest_output = manifest_frame
        .readback_image()
        .expect("read modified-manifest candidate")
        .pixels;
    drop(manifest_frame);
    let manifest_diff = compare(&manifest_output, &baseline, workload.width as usize);
    assert!(manifest_diff.max_abs <= PIXEL_TOLERANCE);
    assert_eq!(manifest_diff.nonfinite_channels, 0);
    assert_eq!(manifest_diff.channels_over_2e_6, 0);

    // With the exact candidate manifest but modified WGSL, the submitted
    // shader must still run through the candidate's two-pass plan. Setting
    // amount to zero makes its output visibly equal to the source image.
    let candidate_shader = std::str::from_utf8(CANDIDATE_SHADER).expect("candidate WGSL is UTF-8");
    let amount_expression = "let amount = clamp(p(0u), 0.0, 1.0);";
    assert_eq!(candidate_shader.matches(amount_expression).count(), 2);
    let submitted_shader = candidate_shader.replace(amount_expression, "let amount = 0.0;");
    assert_ne!(submitted_shader.as_bytes(), CANDIDATE_SHADER);
    registry.enable(
        CANDIDATE_MANIFEST,
        submitted_shader.as_bytes(),
        &["prepare", "main"],
    );

    let (modified_frame, modified_report) =
        gpu_effects::apply_chain_frame(&input, std::slice::from_ref(&effect), true, 32, &|| false)
            .expect("render submitted modified candidate shader");
    assert_eq!(modified_report.effect_passes, 2);
    modified_frame
        .wait_for_gpu_completion()
        .expect("wait for modified candidate shader");
    let modified = modified_frame
        .readback_image()
        .expect("read modified candidate shader")
        .pixels;
    let source_pixels = input.readback_image().expect("read original input").pixels;
    let source_diff = compare(&modified, &source_pixels, workload.width as usize);
    let baseline_diff = compare(&modified, &baseline, workload.width as usize);
    assert!(source_diff.max_abs <= PIXEL_TOLERANCE);
    assert_eq!(source_diff.nonfinite_channels, 0);
    assert_eq!(source_diff.channels_over_2e_6, 0);
    assert!(baseline_diff.max_abs > PIXEL_TOLERANCE * 10.0);
    println!(
        "TURBULENCE_MODIFIED_PACKAGE_JSON={}",
        serde_json::json!({
            "baseline_passes": baseline_report.effect_passes,
            "manifest_modified_passes": manifest_report.effect_passes,
            "shader_modified_passes": modified_report.effect_passes,
            "manifest_modified_vs_baseline_max_abs": manifest_diff.max_abs,
            "shader_modified_vs_input_max_abs": source_diff.max_abs,
            "shader_modified_vs_baseline_max_abs": baseline_diff.max_abs,
            "shader_modified_output_fnv1a64": hash_pixels(&modified),
        })
    );
}

#[test]
#[ignore = "host GPU control; invoked explicitly with serialized GPU slot"]
fn canonical_route_matches_independent_cpu_across_depth_and_hdr_modes() {
    let registry = PackageRegistry::new();
    let workload = Workload {
        label: "depth_hdr_cached_parity",
        width: 3840,
        height: 2160,
        octaves: 4.0,
        lacunarity: 2.0,
        persistence: 0.5,
        scale: 64.0,
        expected_candidate_passes: 1,
    };
    let effect = effect(workload);
    let mut cases = Vec::new();
    let mut parity_failures = Vec::new();

    for depth in [8_u32, 16, 32] {
        for hdr in [false, true] {
            let source = image(workload.width, workload.height);
            let upload_depth = u8::try_from(depth).expect("fixture depths fit in u8");
            let input = GpuFrame::upload_image(&source, upload_depth, hdr)
                .unwrap_or_else(|error| panic!("upload depth={depth} hdr={hdr} fixture: {error}"));
            let oracle_source = input.readback_image().expect("read original parity input");
            let input_before = hash_pixels(&oracle_source.pixels);
            // Finish the complete independent CPU oracle before switching the
            // external plugin registry or submitting effect GPU work.
            let expected_pixels = independent_frame_expected(&oracle_source, &effect, depth);

            registry.enable(OLD_MANIFEST, OLD_SHADER, &["main"]);
            let (direct_frame, direct_report) = gpu_effects::apply_chain_frame(
                &input,
                std::slice::from_ref(&effect),
                hdr,
                depth,
                &|| false,
            )
            .unwrap_or_else(|error| panic!("direct route depth={depth} hdr={hdr}: {error}"));
            assert_eq!(direct_report.effect_passes, 1);
            direct_frame
                .wait_for_gpu_completion()
                .expect("wait for frozen direct route");
            let direct = direct_frame
                .readback_image()
                .expect("read frozen direct output")
                .pixels;
            drop(direct_frame);

            registry.enable(CANDIDATE_MANIFEST, CANDIDATE_SHADER, &["prepare", "main"]);
            let (cached_frame, cached_report) = gpu_effects::apply_chain_frame(
                &input,
                std::slice::from_ref(&effect),
                hdr,
                depth,
                &|| false,
            )
            .unwrap_or_else(|error| panic!("cached route depth={depth} hdr={hdr}: {error}"));
            let expected_candidate_passes = 1;
            assert_eq!(cached_report.effect_passes, expected_candidate_passes);
            assert_eq!(cached_report.precision_passes, u32::from(depth != 32));
            cached_frame
                .wait_for_gpu_completion()
                .expect("wait for cached route");
            let cached = cached_frame
                .readback_image()
                .expect("read cached output")
                .pixels;
            drop(cached_frame);

            let diff = compare(&cached, &expected_pixels, workload.width as usize);
            let legacy_direct_vs_candidate = compare(&cached, &direct, workload.width as usize);
            let worst_index = diff.worst_pixel_index;
            let source_pixels = input
                .readback_image()
                .expect("verify original parity input")
                .pixels;
            let input_after = hash_pixels(&source_pixels);
            let worst_values = serde_json::json!({
                "source_rgba": source_pixels.get(worst_index),
                "independent_cpu_rgba": expected_pixels.get(worst_index),
                "legacy_direct_negative_control_rgba": direct.get(worst_index),
                "canonical_candidate_rgba": cached.get(worst_index),
            });

            let raw32_diagnostic = if depth == 16 && !hdr {
                let raw_input = GpuFrame::upload_image(&source, 32, false)
                    .expect("upload matching raw-32 SDR fixture");
                registry.enable(OLD_MANIFEST, OLD_SHADER, &["main"]);
                let (raw_direct_frame, raw_direct_report) = gpu_effects::apply_chain_frame(
                    &raw_input,
                    std::slice::from_ref(&effect),
                    false,
                    32,
                    &|| false,
                )
                .expect("render raw-32 frozen direct route");
                assert_eq!(raw_direct_report.effect_passes, 1);
                raw_direct_frame
                    .wait_for_gpu_completion()
                    .expect("wait raw-32 direct");
                let raw_direct = raw_direct_frame
                    .readback_image()
                    .expect("read raw-32 direct")
                    .pixels;
                drop(raw_direct_frame);

                registry.enable(CANDIDATE_MANIFEST, CANDIDATE_SHADER, &["prepare", "main"]);
                let (raw_cached_frame, raw_cached_report) = gpu_effects::apply_chain_frame(
                    &raw_input,
                    std::slice::from_ref(&effect),
                    false,
                    32,
                    &|| false,
                )
                .expect("render raw-32 cached route");
                assert_eq!(raw_cached_report.effect_passes, 1);
                raw_cached_frame
                    .wait_for_gpu_completion()
                    .expect("wait raw-32 cached");
                let raw_cached = raw_cached_frame
                    .readback_image()
                    .expect("read raw-32 cached")
                    .pixels;
                drop(raw_cached_frame);
                let raw_source = raw_input
                    .readback_image()
                    .expect("read raw-32 source")
                    .pixels;
                let half_code_distance = |pixel: &[f32; 4]| -> Vec<f64> {
                    pixel
                        .iter()
                        .map(|value| {
                            let scaled = *value as f64 * 65535.0;
                            let fraction = scaled - scaled.floor();
                            (fraction - 0.5).abs()
                        })
                        .collect()
                };
                Some(serde_json::json!({
                    "profile": "same source/effect/time, 32-bit SDR rerender",
                    "pixel_index": worst_index,
                    "pixel_xy": diff.worst_pixel_xy,
                    "source_rgba": raw_source.get(worst_index),
                    "direct_rgba": raw_direct.get(worst_index),
                    "cached_rgba": raw_cached.get(worst_index),
                    "direct_unorm16_half_code_distance": half_code_distance(&raw_direct[worst_index]),
                    "cached_unorm16_half_code_distance": half_code_distance(&raw_cached[worst_index]),
                    "direct_passes": raw_direct_report.effect_passes,
                    "cached_passes": raw_cached_report.effect_passes,
                }))
            } else {
                None
            };

            let quantized_bit_mismatches = if depth == 32 {
                0
            } else {
                exact_pixel_bit_mismatches(&cached, &expected_pixels)
            };
            let case_failed = diff.max_abs > PIXEL_TOLERANCE
                || diff.nonfinite_channels != 0
                || diff.channels_over_2e_6 != 0
                || quantized_bit_mismatches != 0
                || input_before != input_after;
            if case_failed {
                parity_failures.push(format!(
                    "depth={depth} hdr={hdr} cpu_max_abs={} nonfinite={} over_tolerance={} quantized_bit_mismatches={} input_unchanged={}",
                    diff.max_abs, diff.nonfinite_channels, diff.channels_over_2e_6,
                    quantized_bit_mismatches, input_before == input_after
                ));
            }
            let independent_f64_samples = if depth == 32 && hdr {
                Some(sampled_f64_comparison(
                    &oracle_source,
                    &effect,
                    &direct,
                    &cached,
                ))
            } else {
                None
            };
            cases.push(serde_json::json!({
                "depth_bits": depth,
                "hdr": hdr,
                "legacy_direct_negative_control_passes": direct_report.effect_passes,
                "candidate_effect_passes": cached_report.effect_passes,
                "candidate_precision_passes": cached_report.precision_passes,
                "expected_candidate_effect_passes": expected_candidate_passes,
                "input_unchanged": input_before == input_after,
                "input_fnv1a64": input_before,
                "legacy_direct_negative_control_fnv1a64": hash_pixels(&direct),
                "candidate_fnv1a64": hash_pixels(&cached),
                "candidate_vs_independent_cpu": diff,
                "legacy_direct_vs_candidate_diagnostic": legacy_direct_vs_candidate,
                "quantized_bit_mismatches": quantized_bit_mismatches,
                "worst_pixel_values": worst_values,
                "raw32_diagnostic": raw32_diagnostic,
                "independent_f64_samples": independent_f64_samples,
            }));
        }
    }
    println!(
        "TURBULENCE_DEPTH_HDR_PARITY_JSON={}",
        serde_json::json!({
            "fixture": "3840x2160 mixed-alpha HDR-range image; four-octave turbulence; canonical production route is one effect pass at all depths; frozen legacy direct output is diagnostic only",
            "canonical_route": "8/16-bpc Fullwide plus one precision boundary; 32-bpc Q34 direct",
            "cpu_oracle": "independent full-frame f64 turbulence math followed by unchanged project precision pixel function; computed before plugin registry setup",
            "pixel_tolerance": PIXEL_TOLERANCE,
            "cases": cases,
            "parity_failures": &parity_failures,
        })
    );
    assert!(
        parity_failures.is_empty(),
        "canonical route CPU/quantization gates failed: {parity_failures:?}"
    );
}

#[test]
#[ignore = "host GPU control; checks canonical UHD Q34 output against an independent full-frame CPU oracle and retains the frozen direct output as a diagnostic"]
fn default_uhd_q34_matches_independent_f64_full_frame_in_sdr_and_hdr() {
    let registry = PackageRegistry::new();
    let effect = effects::default_effect("turbulence_noise");
    assert_eq!(effect.amount, 1.0);
    for (name, expected) in [
        ("scale", 70.0),
        ("offset_x", 0.0),
        ("offset_y", 0.0),
        ("speed", 0.2),
        ("phase", 0.0),
        ("seed", 1.0),
        ("octaves", 4.0),
        ("lacunarity", 2.0),
        ("persistence", 0.5),
        ("rotation", 0.0),
    ] {
        assert_eq!(
            effects::parameter(&effect, name),
            expected,
            "default {name}"
        );
    }

    for hdr in [false, true] {
        let source = image(3840, 2160);
        let input = GpuFrame::upload_image(&source, 32, hdr)
            .unwrap_or_else(|error| panic!("default UHD upload HDR={hdr}: {error}"));
        let oracle_source = input.readback_image().expect("read input");
        let input_before = hash_pixels(&oracle_source.pixels);
        // Compute every independent f64-oracle pixel before touching the
        // external package registry or submitting effect GPU work.
        let expected = independent_frame_expected(&oracle_source, &effect, 32);

        registry.enable(OLD_MANIFEST, OLD_SHADER, &["main"]);
        let (legacy_frame, legacy_report) =
            gpu_effects::apply_chain_frame(&input, std::slice::from_ref(&effect), hdr, 32, &|| {
                false
            })
            .unwrap_or_else(|error| panic!("default UHD frozen legacy HDR={hdr}: {error}"));
        assert_eq!(legacy_report.effect_passes, 1);
        legacy_frame
            .wait_for_gpu_completion()
            .expect("fence frozen legacy UHD");
        let legacy = legacy_frame
            .readback_image()
            .expect("read frozen legacy UHD")
            .pixels;
        drop(legacy_frame);

        registry.enable(CANDIDATE_MANIFEST, CANDIDATE_SHADER, &["prepare", "main"]);
        let (canonical_frame, canonical_report) =
            gpu_effects::apply_chain_frame(&input, std::slice::from_ref(&effect), hdr, 32, &|| {
                false
            })
            .unwrap_or_else(|error| panic!("default UHD canonical route HDR={hdr}: {error}"));
        assert_eq!(canonical_report.effect_passes, 1, "canonical Q34 HDR={hdr}");
        assert_eq!(
            canonical_report.precision_passes, 0,
            "32-bpc route HDR={hdr}"
        );
        canonical_frame
            .wait_for_gpu_completion()
            .expect("fence canonical UHD route");
        let canonical = canonical_frame
            .readback_image()
            .expect("read canonical UHD output")
            .pixels;
        drop(canonical_frame);

        assert_eq!(canonical.len(), expected.len());
        assert_eq!(canonical.len(), oracle_source.pixels.len());
        let cpu_diff = compare(&canonical, &expected, source.width as usize);
        assert_eq!(cpu_diff.nonfinite_channels, 0, "canonical UHD HDR={hdr}");
        assert!(
            cpu_diff.max_abs <= PIXEL_TOLERANCE,
            "canonical independent f64 UHD HDR={hdr}; max={}",
            cpu_diff.max_abs
        );
        assert_eq!(
            cpu_diff.channels_over_2e_6, 0,
            "canonical independent f64 UHD HDR={hdr}"
        );
        let legacy_diagnostic = compare(&legacy, &canonical, source.width as usize);
        let input_after = input.readback_image().expect("input remains readable");
        assert_eq!(
            hash_pixels(&input_after.pixels),
            input_before,
            "input immutable HDR={hdr}"
        );
        eprintln!(
            "TURBULENCE_DEFAULT_UHD_CPU_GATE {{\"hdr\":{hdr},\"width\":3840,\"height\":2160,\"route\":\"Q34\",\"effect_passes\":{},\"precision_passes\":{},\"cpu_oracle_max_abs\":{},\"cpu_channels_over_2e_6\":{},\"cpu_nonfinite_channels\":{},\"legacy_negative_control_passes\":{},\"legacy_vs_canonical_max_abs\":{},\"legacy_fnv1a64\":\"{}\",\"canonical_fnv1a64\":\"{}\",\"source_immutable\":true}}",
            canonical_report.effect_passes,
            canonical_report.precision_passes,
            cpu_diff.max_abs,
            cpu_diff.channels_over_2e_6,
            cpu_diff.nonfinite_channels,
            legacy_report.effect_passes,
            legacy_diagnostic.max_abs,
            hash_pixels(&legacy),
            hash_pixels(&canonical),
        );
    }
}

#[test]
#[ignore = "host GPU control; invoked explicitly with serialized GPU slot"]
fn cached_turbulence_then_multi_pass_blur_preserves_predecessor_and_input() {
    let result = multi_pass_predecessor_control();
    println!("TURBULENCE_CHAIN_CONTROL_JSON={result}");
}

#[test]
#[ignore = "host GPU benchmark; invoked explicitly with serialized GPU slot"]
fn turbulence_one_pass_vs_cached_lattice_hd_uhd_and_fallback_benchmark() {
    let workloads = [
        Workload {
            label: "hd_1_octave_legacy_direct",
            width: 1920,
            height: 1080,
            octaves: 1.0,
            lacunarity: 1.0,
            persistence: 0.0,
            scale: 64.0,
            expected_candidate_passes: 1,
        },
        Workload {
            label: "uhd_1_octave_legacy_direct",
            width: 3840,
            height: 2160,
            octaves: 1.0,
            lacunarity: 1.0,
            persistence: 0.0,
            scale: 64.0,
            expected_candidate_passes: 1,
        },
        Workload {
            label: "hd_4_octave_legacy_direct",
            width: 1920,
            height: 1080,
            octaves: 4.0,
            lacunarity: 2.0,
            persistence: 0.5,
            scale: 64.0,
            expected_candidate_passes: 1,
        },
        Workload {
            label: "uhd_4_octave",
            width: 3840,
            height: 2160,
            octaves: 4.0,
            lacunarity: 2.0,
            persistence: 0.5,
            scale: 64.0,
            expected_candidate_passes: 2,
        },
        Workload {
            label: "hd_7_octave_fallback",
            width: 1920,
            height: 1080,
            octaves: 7.0,
            lacunarity: 2.25,
            persistence: 0.7,
            scale: 64.0,
            expected_candidate_passes: 1,
        },
        Workload {
            label: "hd_large_layout_fallback",
            width: 1920,
            height: 1080,
            octaves: 4.0,
            lacunarity: 4.0,
            persistence: 0.5,
            scale: 2.0,
            expected_candidate_passes: 1,
        },
    ];
    let chain_preservation_control = multi_pass_predecessor_control();
    let workload_results: Vec<_> = workloads.into_iter().map(measure_workload).collect();
    let route_passes_ok = workload_results.iter().all(|result| {
        result.route_counts.baseline_warmup_one_pass == WARMUPS_PER_BLOCK * 2
            && result.route_counts.baseline_measured_one_pass == MEASURES_PER_ROUTE
            && result.route_counts.candidate_warmup_other == 0
            && result.route_counts.candidate_measured_other == 0
            && if result.workload.expected_candidate_passes == 2 {
                result.route_counts.candidate_warmup_two_pass == WARMUPS_PER_BLOCK * 2
                    && result.route_counts.candidate_measured_two_pass == MEASURES_PER_ROUTE
                    && result.route_counts.candidate_warmup_one_pass == 0
                    && result.route_counts.candidate_measured_one_pass == 0
            } else {
                result.route_counts.candidate_warmup_one_pass == WARMUPS_PER_BLOCK * 2
                    && result.route_counts.candidate_measured_one_pass == MEASURES_PER_ROUTE
                    && result.route_counts.candidate_warmup_two_pass == 0
                    && result.route_counts.candidate_measured_two_pass == 0
            }
    });
    let pixel_gates_ok = workload_results.iter().all(|result| {
        result.gpu_input_unchanged
            && result.correctness.compared_candidate_samples == MEASURES_PER_ROUTE
            && result.correctness.all_pixel_diffs_within_2e_6
            && result.correctness.all_candidate_pass_counts_match
    });
    let baseline_gates_ok = workload_results.iter().all(|result| {
        result.correctness.baseline_repeat_samples == MEASURES_PER_ROUTE - 1
            && result.correctness.baseline_repeats_stable_within_2e_6
    });
    let output = serde_json::json!({
        "schema": "turbulence-cache-benchmark.v2",
        "comparison": "old exact pre-change one-pass package vs exact candidate package; no descriptive-manifest direct control used for timing",
        "old_manifest_sha256": OLD_MANIFEST_SHA256,
        "old_shader_sha256": OLD_SHADER_SHA256,
        "candidate_manifest_sha256": CANDIDATE_MANIFEST_SHA256,
        "candidate_shader_sha256": CANDIDATE_SHADER_SHA256,
        "fixture": {
            "time": "7/24",
            "amount": 0.73,
            "scale": "per_workload",
            "speed": 0.37,
            "seed": 37,
            "offset_x": -31.5,
            "offset_y": 18.25,
            "rotation_degrees": 37.0,
            "phase": -0.4,
            "precision_bpc": 32,
            "hdr": true,
            "input": "deterministic premultiplied RGBA32F with repeating alpha [0,0.2,0.55,1] and HDR channels",
        },
        "measured_samples_per_route": MEASURES_PER_ROUTE,
        "warmups_per_block": WARMUPS_PER_BLOCK,
        "warmups_per_route": WARMUPS_PER_BLOCK * 2,
        "measurements_per_block": MEASURES_PER_BLOCK,
        "block_order": ["old_one_pass:5", "candidate:5", "candidate:5", "old_one_pass:5"],
        "pixel_tolerance": PIXEL_TOLERANCE,
        "single_octave_cache_cost_guard": {
            "minimum_pixels": 4_194_304_u64,
            "policy": "one-octave layouts below this frame size use the direct GPU entrypoint; conservative measured heuristic, not a universal hardware threshold"
        },
        "primary_timing": "apply_chain_frame submission through explicit wait_for_gpu_completion; readback reported separately; full pixel hash/diff computed outside both timed intervals",
        "workspace_and_user_preferences_modified": false,
        "route_pass_counts_ok": route_passes_ok,
        "pixel_gates_ok": pixel_gates_ok,
        "baseline_repeat_gate_ok": baseline_gates_ok,
        "chain_preservation_control": chain_preservation_control,
        "workloads": workload_results,
    });
    println!("TURBULENCE_CACHE_BENCH_JSON={output}");
    assert!(
        route_passes_ok,
        "observed effect pass counts must match the declared production route"
    );
    assert!(
        pixel_gates_ok,
        "every candidate output must match the old one-pass output within the existing 2e-6 gate"
    );
    assert!(
        baseline_gates_ok,
        "repeated baseline pixels must remain within 2e-6"
    );
}

// Narrow portable regression for exact-zero alpha handling. This uses captured
// scalar controls directly and does not depend on a recovery-project/profile file.
fn bitwise_equal(a: &[[f32; 4]], b: &[[f32; 4]]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(left, right)| {
            left.iter()
                .zip(right)
                .all(|(x, y)| x.to_bits() == y.to_bits())
        })
}

fn run_zero_alpha_edge_controls(
    registry: &PackageRegistry,
    profile_time: Time,
    profile_effect: &Effect,
) -> (Vec<serde_json::Value>, bool) {
    // Exercise signed hidden RGB, HDR values, subnormals, and both signed
    // alpha zeros. The positive minimum-subnormal alpha is read back before
    // dispatch so the nonzero-branch control cannot silently become an alpha-0
    // case on a device that flushes texture subnormals.
    let smallest_subnormal = f32::from_bits(1);
    let negative_smallest_subnormal = f32::from_bits(0x8000_0001);
    let edge_image = Image {
        role: ImageRole::Color,
        width: 6,
        height: 1,
        time: profile_time,
        pixels: vec![
            [-0.0, 0.0, -0.0, 0.0],
            [0.25, 0.5, -0.125, -0.0],
            [1.0, -2.0, 3.0, 0.0],
            [smallest_subnormal, negative_smallest_subnormal, -0.0, 0.0],
            [0.1, 0.2, 0.3, 1.0],
            [0.1, 0.2, 0.3, smallest_subnormal],
        ],
    };
    let edge_input =
        GpuFrame::upload_image(&edge_image, 32, true).expect("upload edge-value controls");
    let edge_input_pixels = edge_input
        .readback_image()
        .expect("read back edge-value input")
        .pixels;
    assert!(
        bitwise_equal(&edge_input_pixels, &edge_image.pixels),
        "RGBA32F upload/readback must preserve signed zeros and subnormal controls"
    );

    let mut edge_control_results = Vec::new();
    for (amount_label, amount) in [("zero", 0.0), ("interior", 0.37), ("one", 1.0)] {
        // Keep the authored seed, octave count and time while varying only the
        // amount across the endpoints and an interior value.
        let mut edge_effect = profile_effect.clone();
        edge_effect.amount = amount;
        registry.enable(OLD_MANIFEST, OLD_SHADER, &["main"]);
        let (edge_old, old_report) = gpu_effects::apply_chain_frame(
            &edge_input,
            std::slice::from_ref(&edge_effect),
            edge_input.hdr(),
            u32::from(edge_input.depth()),
            &|| false,
        )
        .expect("render legacy edge-value control");
        assert_eq!(old_report.effect_passes, 1);
        edge_old
            .wait_for_gpu_completion()
            .expect("legacy edge completion");
        let edge_old_pixels = edge_old
            .readback_image()
            .expect("legacy edge readback")
            .pixels;
        registry.enable(CANDIDATE_MANIFEST, CANDIDATE_SHADER, &["prepare", "main"]);
        let (edge_candidate, candidate_report) = gpu_effects::apply_chain_frame(
            &edge_input,
            std::slice::from_ref(&edge_effect),
            edge_input.hdr(),
            u32::from(edge_input.depth()),
            &|| false,
        )
        .expect("render optimized edge-value control");
        assert_eq!(candidate_report.effect_passes, 1);
        edge_candidate
            .wait_for_gpu_completion()
            .expect("optimized edge completion");
        let edge_candidate_pixels = edge_candidate
            .readback_image()
            .expect("optimized edge readback")
            .pixels;
        // Independent mathematical oracle for hidden RGB at exact signed-zero
        // alpha. The generated-noise term is exactly zero, so this does not
        // duplicate the optimized shader's branch or hash/noise implementation.
        // Positive minimum-subnormal alpha at pixel 5 is deliberately excluded.
        let mut zero_alpha_max_error = 0.0_f32;
        let mut zero_alpha_samples = 0usize;
        for (pixel_index, src) in edge_input_pixels.iter().enumerate().take(4) {
            assert_eq!(src[3], 0.0, "control pixel {pixel_index} has zero alpha");
            for channel in 0..3 {
                let expected = (f64::from(src[channel]) * (1.0_f64 - amount)) as f32;
                for (route, output) in [
                    ("frozen", &edge_old_pixels[pixel_index]),
                    ("candidate", &edge_candidate_pixels[pixel_index]),
                ] {
                    assert!(
                        output[channel].is_finite(),
                        "{route} zero-alpha RGB is finite"
                    );
                    let error = (output[channel] - expected).abs();
                    zero_alpha_max_error = zero_alpha_max_error.max(error);
                    assert!(
                        error <= PIXEL_TOLERANCE,
                        "{route} independent zero-alpha oracle mismatch: amount={amount_label}, pixel={pixel_index}, channel={channel}, expected={expected:?}, actual={:?}, abs_error={error:?}",
                        output[channel]
                    );
                }
            }
            for (route, output) in [
                ("frozen", &edge_old_pixels[pixel_index]),
                ("candidate", &edge_candidate_pixels[pixel_index]),
            ] {
                assert_eq!(
                    output[3].to_bits(),
                    src[3].to_bits(),
                    "{route} must preserve signed-zero alpha bits at pixel {pixel_index}"
                );
            }
            zero_alpha_samples += 1;
        }
        assert!(
            bitwise_equal(&edge_candidate_pixels, &edge_old_pixels),
            "full f32 bit patterns differ for amount={amount_label} ({amount})"
        );
        assert!(
            bitwise_equal(
                &edge_input
                    .readback_image()
                    .expect("recheck edge input")
                    .pixels,
                &edge_input_pixels
            ),
            "edge-value dispatch must preserve its source texture"
        );
        edge_control_results.push(serde_json::json!({
            "amount_label": amount_label,
            "amount": amount,
            "time": format!("{}/{}", edge_input.time().num, edge_input.time().den),
            "seed": edge_effect.params.get("seed"),
            "octaves": edge_effect.params.get("octaves"),
            "positive_alpha_min_subnormal_reaches_input": edge_input_pixels[5][3].to_bits() == smallest_subnormal.to_bits(),
            "zero_alpha_independent_oracle_samples_per_route": zero_alpha_samples,
            "zero_alpha_independent_oracle_max_abs": zero_alpha_max_error,
            "exact_full_f32_bit_match": bitwise_equal(&edge_candidate_pixels, &edge_old_pixels),
            "legacy_hash": hash_pixels(&edge_old_pixels),
            "optimized_hash": hash_pixels(&edge_candidate_pixels),
        }));
    }

    (
        edge_control_results,
        bitwise_equal(&edge_input_pixels, &edge_image.pixels),
    )
}

#[test]
#[ignore = "serialized native GPU signed-zero/subnormal preflight; run before performance measurements"]
fn portable_zero_alpha_signed_subnormal_edge_regression() {
    let registry = PackageRegistry::new();
    let mut profile_effect = effects::default_effect("turbulence_noise");
    profile_effect.amount = 1.0;
    profile_effect.params.insert("octaves".into(), 8.0);
    profile_effect
        .params
        .insert("rotation".into(), 9.180468750000001);
    profile_effect.params.insert("scale".into(), 59.31328125);
    let profile_time = Time::new(19, 12).expect("captured profile time");
    let (controls, input_bit_patterns_preserved) =
        run_zero_alpha_edge_controls(&registry, profile_time, &profile_effect);
    assert!(
        input_bit_patterns_preserved,
        "RGBA32F input bits must remain unchanged"
    );
    println!(
        "TURBULENCE_ZERO_ALPHA_PORTABLE_JSON={}",
        serde_json::json!({
            "source": "captured profile parameter values; no recovery-project fixture",
            "time": "19/12",
            "octaves": 8.0,
            "rotation": 9.180468750000001,
            "scale": 59.31328125,
            "input_bit_patterns_preserved": input_bit_patterns_preserved,
            "controls": controls,
        })
    );
}

#[test]
#[ignore = "serialized native GPU Q34 1..4 octave gate; full-frame independent f64 comparison at the existing 2e-6 tolerance"]
fn fixed_q30_34_one_to_four_octaves_match_independent_f64_full_frames() {
    let registry = PackageRegistry::new();
    registry.enable(CANDIDATE_MANIFEST, CANDIDATE_SHADER, &["prepare", "main"]);
    let mut cases = Vec::new();
    for octaves in 1..=3 {
        cases.push((format!("low-octave-{octaves}"), 512, 288, octaves, false));
    }
    // Retain the exact four-octave benchmark controls at HD and UHD. The large
    // vertical lattice span makes the existing cache layout refuse, so Q34 is
    // the direct 32-bpc candidate. Default UHD4 stays on the existing cache
    // route and is covered by the separate cache-precedence full-frame test.
    cases.push((
        "benchmark-50k-hd-four-octave".to_owned(),
        1920,
        1080,
        4,
        true,
    ));
    cases.push((
        "benchmark-50k-uhd-four-octave".to_owned(),
        3840,
        2160,
        4,
        true,
    ));

    for (label, width, height, octaves, benchmark_controls) in cases {
        let mut source = image(width, height);
        source.time = if benchmark_controls {
            Time::new(45, 24).expect("Fullwide benchmark time")
        } else {
            Time::new(19, 12).expect("Recovery reference time")
        };
        let mut configured = effects::default_effect("turbulence_noise");
        if benchmark_controls {
            configured.amount = 0.625;
            for (name, value) in [
                ("scale", 2.0),
                ("offset_x", 50_000.0),
                ("offset_y", -7.0),
                ("rotation", 13.0),
                ("speed", 0.2),
                ("phase", -0.3),
                ("seed", 7.0),
                ("octaves", 4.0),
                ("lacunarity", 2.0),
                ("persistence", 0.5),
            ] {
                configured.params.insert(name.into(), value);
            }
        } else {
            configured.amount = 0.73;
            for (name, value) in [
                ("scale", 59.31328125),
                ("offset_x", -31.50000011920929),
                ("offset_y", 18.25000023841858),
                ("rotation", 9.180468750000001),
                ("speed", 0.37),
                ("phase", -0.4),
                ("seed", 37.0),
                ("octaves", f64::from(octaves)),
                ("lacunarity", 2.0),
                ("persistence", 0.5),
            ] {
                configured.params.insert(name.into(), value);
            }
        }
        let input = GpuFrame::upload_image(&source, 32, true)
            .unwrap_or_else(|error| panic!("{label}: HDR upload: {error}"));
        let before = hash_pixels(&input.readback_image().expect("read immutable input").pixels);
        let (frame, report) = gpu_effects::apply_chain_frame(
            &input,
            std::slice::from_ref(&configured),
            true,
            32,
            &|| false,
        )
        .unwrap_or_else(|error| panic!("{label}: Q34 dispatch: {error}"));
        assert_eq!(report.effect_passes, 1, "{label}: direct Q34 pass");
        assert_eq!(report.precision_passes, 0, "{label}: 32-bpc route");
        frame
            .wait_for_gpu_completion()
            .expect("Q34 completion fence");
        let actual = frame.readback_image().expect("read Q34 output").pixels;
        assert_eq!(actual.len(), source.pixels.len(), "{label}: full frame");
        let mut maximum_delta = 0.0f64;
        let mut over_tolerance = 0u64;
        for y in 0..height {
            for x in 0..width {
                let index = (y * width + x) as usize;
                let expected =
                    independent_f64_expected_octaves(&source, &configured, x, y, octaves as usize)
                        .1;
                for channel in 0..4 {
                    let delta =
                        (f64::from(actual[index][channel]) - f64::from(expected[channel])).abs();
                    maximum_delta = maximum_delta.max(delta);
                    over_tolerance += u64::from(delta > f64::from(PIXEL_TOLERANCE));
                }
            }
        }
        assert_eq!(
            over_tolerance, 0,
            "{label}: max absolute delta {maximum_delta}"
        );
        assert_eq!(
            before,
            hash_pixels(
                &input
                    .readback_image()
                    .expect("read input after dispatch")
                    .pixels
            ),
            "{label}: resident input remains immutable"
        );
    }
}

#[test]
#[ignore = "native GPU Q30.34 recovery gate; invoke explicitly with serialized GPU slot"]
fn fixed_q30_34_high_octaves_match_independent_f64_at_predeclared_samples() {
    let registry = PackageRegistry::new();
    registry.enable(CANDIDATE_MANIFEST, CANDIDATE_SHADER, &["prepare", "main"]);
    // Frozen witness controls include the original UHD 8-octave red case and
    // two additive stress controls. HD4 is the direct one-pass control; its
    // additive UHD4 twin selects the existing two-pass cache route.
    let cases = [
        (1920, 1080, 4, 2.0, -37.0, -0.4, 64.0, 7, 24, 1),
        (1920, 1080, 5, 1.0, -37.0, -0.4, 59.31328125, 19, 12, 1),
        // Restored original HD6 red witness: lacunarity 4, rotation 37,
        // phase +0.25, scale 64, at time 7/24.
        (1920, 1080, 6, 4.0, 37.0, 0.25, 64.0, 7, 24, 1),
        (
            1920,
            1080,
            7,
            1.25,
            9.180468750000001,
            -0.4,
            59.31328125,
            19,
            12,
            1,
        ),
        (
            1920,
            1080,
            8,
            2.0,
            9.180468750000001,
            -0.4,
            59.31328125,
            19,
            12,
            1,
        ),
        (3840, 2160, 5, 4.0, -37.0, -0.4, 59.31328125, 19, 12, 1),
        (
            3840,
            2160,
            8,
            2.0,
            9.180468750000001,
            -0.4,
            59.31328125,
            19,
            12,
            1,
        ),
        (1920, 1080, 7, 4.0, -37.0, -0.4, 59.31328125, 19, 12, 1),
        (3840, 2160, 6, 1.25, 37.0, -0.4, 59.31328125, 19, 12, 1),
        // Same controls as HD4; UHD's existing depth-32 four-octave selector
        // adds a prepare dispatch and therefore has two physical effect passes.
        (3840, 2160, 4, 2.0, -37.0, -0.4, 64.0, 7, 24, 2),
    ];
    for (
        case,
        &(
            width,
            height,
            octaves,
            lacunarity,
            rotation,
            phase,
            scale,
            time_num,
            time_den,
            expected_passes,
        ),
    ) in cases.iter().enumerate()
    {
        let mut source = image(width, height);
        source.time = Time::new(time_num, time_den).unwrap();
        // image() contains HDR values above 1, so every input here is uploaded as HDR.
        let input = GpuFrame::upload_image(&source, 32, true)
            .unwrap_or_else(|error| panic!("Q34 input case {case}: {error}"));
        let before = hash_pixels(&input.readback_image().unwrap().pixels);
        let mut configured = effect(Workload {
            label: "q34_witness",
            width,
            height,
            octaves: f64::from(octaves),
            lacunarity,
            persistence: 0.5,
            scale,
            expected_candidate_passes: expected_passes,
        });
        configured.amount = 0.73;
        configured
            .params
            .insert("offset_x".into(), -31.50000011920929);
        configured
            .params
            .insert("offset_y".into(), 18.25000023841858);
        configured.params.insert("rotation".into(), rotation);
        configured.params.insert("phase".into(), phase);
        configured.params.insert("speed".into(), 0.37);
        let (frame, report) =
            gpu_effects::apply_chain_frame(&input, &[configured.clone()], true, 32, &|| false)
                .unwrap_or_else(|error| panic!("Q34 dispatch case {case}: {error}"));
        assert_eq!(report.effect_passes, expected_passes);
        frame.wait_for_gpu_completion().unwrap();
        let actual = frame.readback_image().unwrap().pixels;
        let points = [
            (1, 0),
            (width - 2, 0),
            (1, height - 1),
            (width - 1, height - 1),
            (width / 2 + 1, height / 2),
            (width / 2 + 1, 0),
            (width / 2 + 1, height - 1),
            (0, height / 2 + 1),
            (width - 2, height / 2),
            (width / 4 + 1, height / 4),
            (3 * width / 4 + 1, height / 4),
            (width / 4 + 1, 3 * height / 4),
            (3 * width / 4 + 1, 3 * height / 4),
        ];
        for (x, y) in points {
            let expected =
                independent_f64_expected_octaves(&source, &configured, x, y, octaves as usize).1;
            let got = actual[(y * width + x) as usize];
            for channel in 0..4 {
                assert!((got[channel]-expected[channel]).abs()<=PIXEL_TOLERANCE,"case {case} {width}x{height} {octaves} octaves lac={lacunarity} rotation={rotation} at ({x},{y}) channel {channel}: got {}, expected {}",got[channel],expected[channel]);
            }
        }
        assert_eq!(
            before,
            hash_pixels(&input.readback_image().unwrap().pixels),
            "Q34 dispatch must leave the resident input immutable"
        );
    }
    for target in [
        -1.0 - 2.0_f64.powi(-25),
        -1.0 + 2.0_f64.powi(-25),
        1.0 - 2.0_f64.powi(-25),
        1.0 + 2.0_f64.powi(-25),
    ] {
        let source = image(64, 64);
        let input =
            GpuFrame::upload_image(&source, 32, true).expect("valid HDR floor-boundary fixture");
        let mut configured = effect(Workload {
            label: "q34_floor_boundary",
            width: 64,
            height: 64,
            octaves: 5.0,
            lacunarity: 1.0,
            persistence: 0.5,
            scale: 1000.0,
            expected_candidate_passes: 1,
        });
        configured.params.insert("rotation".into(), 0.0);
        configured.params.insert("speed".into(), 0.0);
        configured.params.insert("offset_x".into(), 0.0);
        configured.params.insert("offset_y".into(), 0.0);
        configured
            .params
            .insert("phase".into(), target - 32.0 / 1000.0);
        let (frame, report) =
            gpu_effects::apply_chain_frame(&input, &[configured.clone()], true, 32, &|| false)
                .expect("dispatch Q floor-boundary case");
        assert_eq!(report.effect_passes, 1);
        frame.wait_for_gpu_completion().unwrap();
        let actual = frame.readback_image().unwrap().pixels[(32 * 64 + 32) as usize];
        let expected = independent_f64_expected_octaves(&source, &configured, 32, 32, 5).1;
        for channel in 0..4 {
            assert!(
                (actual[channel] - expected[channel]).abs() <= PIXEL_TOLERANCE,
                "Q34 floor target {target} channel {channel}: {} vs {}",
                actual[channel],
                expected[channel]
            );
        }
    }
}
