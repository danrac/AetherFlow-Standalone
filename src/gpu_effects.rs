//! Verified external WGSL effects on a shared, cached wgpu device.
//!
//! GPU frames stay resident through contiguous effects. CPU `Image` callers
//! use explicit upload/readback wrappers; compositor callers pass a
//! `GpuFrame` directly and can continue downstream without mapping pixels.

pub(crate) const MAX_NATIVE_EFFECT_BATCH:usize=64;
use crate::{
    document::Effect,
    error,
    gpu_frame::{create_frame_texture, GpuFrame},
    plugin_api::{self, RegisteredPlugin, GPU_EFFECT_ABI, GPU_EFFECT_KIND},
    render::Image,
    Result,
};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Mutex, OnceLock},
    time::Instant,
};
use wgpu::util::DeviceExt;

const MAX_PARAMETERS: usize = 256;
// Bound external/plugin variants while retaining the shipped catalog and
// built-in precision/fusion variants across effect changes.
const MAX_CACHED_EFFECT_PIPELINES: usize = 256;
const MAX_IMAGE_BYTES: u64 = 512 * 1024 * 1024;

const CHROMA_KEY_MANIFEST: &[u8] =
    include_bytes!("../examples/plugins/external-builtin-chroma-key/aetherflow-effect.json");
const CHROMA_KEY_SHADER: &str =
    include_str!("../examples/plugins/external-builtin-chroma-key/chroma_key.wgsl");
const LUMA_KEY_MANIFEST: &[u8] =
    include_bytes!("../examples/plugins/external-builtin-luma-key/aetherflow-effect.json");
const LUMA_KEY_SHADER: &str =
    include_str!("../examples/plugins/external-builtin-luma-key/luma_key.wgsl");
const TURBULENCE_NOISE_ID: &str = "com.aetherflow.builtin.turbulence-noise";
const TURBULENCE_MANIFEST: &[u8] =
    include_bytes!("../examples/plugins/external-builtin-turbulence/aetherflow-effect.json");
const TURBULENCE_SHADER: &str =
    include_str!("../examples/plugins/external-builtin-turbulence/turbulence_noise.wgsl");
pub(crate) const TURBULENCE_LEGACY_MANIFEST: &[u8] =
    include_bytes!("builtin_effects/turbulence-noise-legacy/aetherflow-effect.json");
pub(crate) const TURBULENCE_LEGACY_SHADER: &str =
    include_str!("builtin_effects/turbulence-noise-legacy/turbulence_noise.wgsl");
pub(crate) const TURBULENCE_LEGACY_ZERO_ALPHA_SHADER: &str =
    include_str!("builtin_effects/turbulence-noise-legacy/turbulence_noise_zero_alpha.wgsl");
const HUE_MANIFEST: &[u8] =
    include_bytes!("../examples/plugins/external-hue/aetherflow-effect.json");
const HUE_SHADER: &str = include_str!("../examples/plugins/external-hue/external_hue.wgsl");
const WAVE_MANIFEST: &[u8] =
    include_bytes!("../examples/plugins/external-builtin-wave/aetherflow-effect.json");
const WAVE_SHADER: &str = include_str!("../examples/plugins/external-builtin-wave/wave.wgsl");
const WAVE_TERMINAL_SHADER: &str = include_str!("builtin_effects/wave_terminal_blend.wgsl");
const WAVE_TERMINAL_PIPELINE_ID: &str = "internal/shipped-wave-terminal-blend-v1";

const TURBULENCE_HUE_FUSED_SHADER: &str =
    include_str!("builtin_effects/turbulence-noise-legacy/fused_turbulence_hue.wgsl");
const TURBULENCE_HUE_FUSED_ZERO_ALPHA_SHADER: &str =
    include_str!("builtin_effects/turbulence-noise-legacy/fused_turbulence_hue_zero_alpha.wgsl");
const TURBULENCE_HUE_TERMINAL_LEGACY_SHADER: &str = include_str!(
    "builtin_effects/turbulence-noise-legacy/fused_turbulence_hue_terminal_legacy.wgsl"
);
const TURBULENCE_HUE_TERMINAL_LEGACY_ZERO_SHADER: &str = include_str!(
    "builtin_effects/turbulence-noise-legacy/fused_turbulence_hue_zero_alpha_terminal_legacy.wgsl"
);
const TURBULENCE_HUE_TERMINAL_Q34_SHADER: &str =
    include_str!("builtin_effects/turbulence-noise-legacy/fused_turbulence_hue_terminal_q34.wgsl");
const TURBULENCE_HUE_TERMINAL_Q34_ZERO_SHADER: &str = include_str!(
    "builtin_effects/turbulence-noise-legacy/fused_turbulence_hue_zero_alpha_terminal_q34.wgsl"
);
const TURBULENCE_HUE_TERMINAL_PIPELINE_ID: &str = "internal/turbulence-hue-terminal-blend-v1";
const TURBULENCE_HUE_FUSION_PIPELINE_ID: &str = "internal/turbulence-hue-fusion-v1";
const TURBULENCE_Q34_SHADER: &str =
    include_str!("builtin_effects/turbulence-noise-legacy/turbulence_noise_q34.wgsl");
const TURBULENCE_Q34_ZERO_ALPHA_SHADER: &str =
    include_str!("builtin_effects/turbulence-noise-legacy/turbulence_noise_q34_zero_alpha.wgsl");
const TURBULENCE_HUE_Q34_FUSED_SHADER: &str =
    include_str!("builtin_effects/turbulence-noise-legacy/fused_turbulence_hue_q34.wgsl");
const TURBULENCE_HUE_Q34_FUSED_ZERO_ALPHA_SHADER: &str = include_str!(
    "builtin_effects/turbulence-noise-legacy/fused_turbulence_hue_q34_zero_alpha.wgsl"
);
const TURBULENCE_Q34_MARKER_SLOT: usize = 30;
const TURBULENCE_Q34_WORDS_START: usize = 31;
const TURBULENCE_Q34_WORDS: usize = 96;

/// Optional affine coordinate system for the exact shipped Turbulence effect.
/// `local_from_target` maps output pixel indices to authored layer-local pixel
/// indices; callers bake the pixel-center convention into its translation.
/// The extent is the authored local layer size and defines the effect rotation
/// pivot. Other effects and no-domain calls keep their existing coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurbulenceDomain {
    pub local_from_target: [f64; 6],
    pub local_extent: [f64; 2],
}

impl TurbulenceDomain {
    pub(crate) fn validated(self) -> Result<Self> {
        if !self.local_from_target.into_iter().all(f64::is_finite)
            || !self.local_extent.into_iter().all(f64::is_finite)
            || self.local_extent[0] <= 0.0
            || self.local_extent[1] <= 0.0
        {
            return Err(error(
                "INVALID_VALUE",
                "gpu-effects.turbulence-domain",
                "domain affine and positive local extent must be finite",
            ));
        }
        let determinant = self.local_from_target[0] * self.local_from_target[3]
            - self.local_from_target[1] * self.local_from_target[2];
        if !determinant.is_finite() || determinant == 0.0 {
            return Err(error(
                "INVALID_VALUE",
                "gpu-effects.turbulence-domain",
                "domain affine must be invertible",
            ));
        }
        Ok(self.canonicalized())
    }

    fn canonicalized(self) -> Self {
        let normalize = |value: f64| if value == 0.0 { 0.0 } else { value };
        Self {
            local_from_target: self.local_from_target.map(normalize),
            local_extent: self.local_extent.map(normalize),
        }
    }

    pub(crate) fn cse_words(self) -> Vec<u64> {
        let domain = self.canonicalized();
        let mut words = Vec::with_capacity(9);
        words.push(1);
        words.extend(domain.local_from_target.into_iter().map(f64::to_bits));
        words.extend(domain.local_extent.into_iter().map(f64::to_bits));
        words
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TurbulencePrecision {
    LegacyF32,
    FixedQ30_34,
}

/// Build six signed Q30.34 affine coefficients for each octave. `values` is
/// `resolved` is schema-validated; no raw uniform slots are inspected here.
#[cfg(test)]
fn turbulence_q30_34_words(
    width: u32,
    height: u32,
    time_seconds: f64,
    resolved: &std::collections::BTreeMap<String, f64>,
) -> Option<[u32; TURBULENCE_Q34_WORDS]> {
    turbulence_q30_34_words_with_domain(width, height, time_seconds, resolved, None)
}

fn turbulence_q30_34_words_with_domain(
    width: u32,
    height: u32,
    time_seconds: f64,
    resolved: &std::collections::BTreeMap<String, f64>,
    domain: Option<&TurbulenceDomain>,
) -> Option<[u32; TURBULENCE_Q34_WORDS]> {
    if width == 0 || height == 0 || width > 8192 || height > 8192 || !time_seconds.is_finite() {
        return None;
    }
    let get = |name: &str| resolved.get(name).copied();
    let amount = get("amount")?;
    let scale = get("scale")?;
    let ox = get("offset_x")?;
    let oy = get("offset_y")?;
    let rotation = get("rotation")?;
    let speed = get("speed")?;
    let phase = get("phase")?;
    let seed = get("seed")?;
    let octaves = get("octaves")?;
    let lacunarity = get("lacunarity")?;
    let persistence = get("persistence")?;
    if ![
        amount,
        scale,
        ox,
        oy,
        rotation,
        speed,
        phase,
        seed,
        octaves,
        lacunarity,
        persistence,
    ]
    .into_iter()
    .all(f64::is_finite)
        || !(0.0..=1.0).contains(&amount)
        || !(2.0..=1000.0).contains(&scale)
        || !(-100_000.0..=100_000.0).contains(&ox)
        || !(-100_000.0..=100_000.0).contains(&oy)
        || !(-360.0..=360.0).contains(&rotation)
        || !(-10.0..=10.0).contains(&speed)
        || !(-1000.0..=1000.0).contains(&phase)
        || !(0.0..=65_535.0).contains(&seed)
        || !(1.0..=8.0).contains(&octaves)
        || octaves.fract() != 0.0
        || !(1.0..=4.0).contains(&lacunarity)
        || !(0.0..=1.0).contains(&persistence)
    {
        return None;
    }
    let n = octaves as u32;
    let w = f64::from(width);
    let h = f64::from(height);
    let local_extent = domain.map_or([w, h], |domain| domain.local_extent);
    let local_from_target = domain.map_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], |domain| {
        domain.local_from_target
    });
    let lac = lacunarity;
    let time_speed = time_seconds * speed;
    let envelope = if let Some(domain) = domain {
        let matrix = domain.local_from_target;
        let center_x = local_extent[0] * 0.5;
        let center_y = local_extent[1] * 0.5;
        let angle = rotation.to_radians();
        let co = angle.cos();
        let si = angle.sin();
        let mut max_x = 0.0f64;
        let mut max_y = 0.0f64;
        for (pixel_x, pixel_y) in [
            (0.0, 0.0),
            (w - 1.0, 0.0),
            (0.0, h - 1.0),
            (w - 1.0, h - 1.0),
        ] {
            let local_x = matrix[0] * pixel_x + matrix[2] * pixel_y + matrix[4];
            let local_y = matrix[1] * pixel_x + matrix[3] * pixel_y + matrix[5];
            let dx = local_x - center_x;
            let dy = local_y - center_y;
            let x = (dx * co - dy * si + center_x + ox) / scale + time_speed + phase;
            let y = (dx * si + dy * co + center_y + oy) / scale;
            if !x.is_finite() || !y.is_finite() {
                return None;
            }
            max_x = max_x.max(x.abs());
            max_y = max_y.max(y.abs());
        }
        max_x.max(max_y) * lac.powi(n as i32 - 1) * (1.0 + 2.0_f64.powi(-18)) + 2.0
    } else {
        ((w + h * 0.5 + ox.abs()) / scale + time_speed.abs() + phase.abs())
            .max((w * 0.5 + h + oy.abs()) / scale)
            * lac.powi(n as i32 - 1)
            * (1.0 + 2.0_f64.powi(-18))
            + 2.0
    };
    if !envelope.is_finite() || envelope >= 2.0_f64.powi(29) {
        return None;
    }
    // The Q30.34 bound above proves limb/hash safety. For the newly admitted
    // 1..4 octave cohort, also constrain scalar f64 affine reassociation error
    // to remain negligible beside one Q LSB. Existing 5..8 admissions retain
    // their previously reviewed envelope.
    if n <= 4 && envelope >= 2.0_f64.powi(18) {
        return None;
    }
    let angle = rotation.to_radians();
    let co = angle.cos();
    let si = angle.sin();
    let qscale = 2.0_f64.powi(34);
    let limit = 2.0_f64.powi(63);
    let mut words = [0u32; TURBULENCE_Q34_WORDS];
    let mut freq = 1.0f64;
    for octave in 0..n {
        let (x_a, x_b, x_c, y_a, y_b, y_c) = if let Some(_domain) = domain {
            let local_center_x = local_extent[0] * 0.5;
            let local_center_y = local_extent[1] * 0.5;
            let x_a = (co * local_from_target[0] - si * local_from_target[1]) / scale;
            let x_b = (co * local_from_target[2] - si * local_from_target[3]) / scale;
            let x_c = (co * (local_from_target[4] - local_center_x)
                - si * (local_from_target[5] - local_center_y)
                + local_center_x
                + ox)
                / scale
                + time_speed
                + phase;
            let y_a = (si * local_from_target[0] + co * local_from_target[1]) / scale;
            let y_b = (si * local_from_target[2] + co * local_from_target[3]) / scale;
            let y_c = (si * (local_from_target[4] - local_center_x)
                + co * (local_from_target[5] - local_center_y)
                + local_center_y
                + oy)
                / scale;
            (x_a, x_b, x_c, y_a, y_b, y_c)
        } else {
            (
                co / scale,
                -si / scale,
                (w * 0.5 + ox) / scale + time_speed + phase,
                si / scale,
                co / scale,
                (h * 0.5 + oy) / scale,
            )
        };
        // Q34 affine uniforms are evaluated relative to the output-frame
        // center. Keep the no-domain expression above byte-for-byte equivalent
        // to its historical coefficients; mapped domains compose that center
        // into the local affine translation before octave scaling.
        let coefficients = if domain.is_some() {
            [
                x_a * freq,
                x_b * freq,
                (x_c + x_a * w * 0.5 + x_b * h * 0.5) * freq,
                y_a * freq,
                y_b * freq,
                (y_c + y_a * w * 0.5 + y_b * h * 0.5) * freq,
            ]
        } else {
            [
                x_a * freq,
                x_b * freq,
                x_c * freq,
                y_a * freq,
                y_b * freq,
                y_c * freq,
            ]
        };
        let mut q = [0i64; 6];
        for (i, value) in coefficients.into_iter().enumerate() {
            let scaled = value * qscale;
            if !scaled.is_finite() || scaled.abs() >= limit {
                return None;
            }
            let rounded = scaled.round_ties_even();
            if rounded.abs() >= limit {
                return None;
            }
            q[i] = rounded as i64;
        }
        // Prove every signed multiply, pre-shift sum, post-shift + intercept
        // remains strictly inside signed 64-bit range at every admitted pixel.
        let dx = i128::from(width);
        let dy = i128::from(height);
        let abs = |v: i64| i128::from(v).abs();
        for (a, b, intercept) in [(q[0], q[1], q[2]), (q[3], q[4], q[5])] {
            let bound = abs(a) * dx + abs(b) * dy;
            if bound > i128::from(i64::MAX) {
                return None;
            }
            let shifted = (bound + 1) / 2 + abs(intercept);
            if shifted > i128::from(i64::MAX) {
                return None;
            }
        }
        let base = octave as usize * 12;
        for (i, value) in q.into_iter().enumerate() {
            let raw = value as u64;
            words[base + i * 2] = raw as u32;
            words[base + i * 2 + 1] = (raw >> 32) as u32;
        }
        freq *= lac;
    }
    Some(words)
}

fn install_turbulence_q30_34(
    values: &mut [f32; MAX_PARAMETERS],
    words: &[u32; TURBULENCE_Q34_WORDS],
) {
    values[TURBULENCE_Q34_MARKER_SLOT] = 2.0;
    for (i, word) in words.iter().enumerate() {
        values[TURBULENCE_Q34_WORDS_START + i] = f32::from_bits(*word);
    }
}

/// Prove that the old direct shader's largest octave lattice coordinates stay
/// finite and well inside the signed-i32 floor/hash domain. Unsafe inputs keep
/// the original direct GPU shader, since skipping NaN noise would change NaN*0.
fn turbulence_zero_alpha_envelope_safe(
    width: u32,
    height: u32,
    time_seconds: f32,
    values: &[f32; MAX_PARAMETERS],
) -> bool {
    if width == 0 || height == 0 || width > 8192 || height > 8192 || !time_seconds.is_finite() {
        return false;
    }
    let amount = values[0];
    let scale = values[1];
    let ox = values[2];
    let oy = values[3];
    let rotation = values[4];
    let speed = values[5];
    let phase = values[6];
    let seed = values[7];
    let octaves = values[8];
    let lacunarity = values[9];
    let persistence = values[10];
    if ![
        amount,
        scale,
        ox,
        oy,
        rotation,
        speed,
        phase,
        seed,
        octaves,
        lacunarity,
        persistence,
    ]
    .into_iter()
    .all(f32::is_finite)
        || !(0.0..=1.0).contains(&amount)
        || !(2.0..=1000.0).contains(&scale)
        || !(-360.0..=360.0).contains(&rotation)
        || !(-10.0..=10.0).contains(&speed)
        || !(-1000.0..=1000.0).contains(&phase)
        || !(-100_000.0..=100_000.0).contains(&ox)
        || !(-100_000.0..=100_000.0).contains(&oy)
        || !(0.0..=65_535.0).contains(&seed)
        || !(1.0..=8.0).contains(&octaves)
        || !(1.0..=4.0).contains(&lacunarity)
        || !(0.0..=1.0).contains(&persistence)
    {
        return false;
    }
    let octave_count = octaves.round() as i32;
    if octaves.fract() != 0.0 {
        return false;
    }

    // cos/sin are bounded by one. The sums below bound each rotated numerator
    // in L1 without depending on a particular Metal trigonometric result.
    let w = f64::from(width);
    let h = f64::from(height);
    let coordinate_x = (w + h * 0.5 + f64::from(ox).abs()) / f64::from(scale)
        + (f64::from(time_seconds) * f64::from(speed)).abs()
        + f64::from(phase).abs();
    let coordinate_y = (w * 0.5 + h + f64::from(oy).abs()) / f64::from(scale);
    let max_base = coordinate_x.max(coordinate_y);
    // One extra lacunarity multiplication beyond the largest sampled octave
    // covers f32 recurrence rounding; this is a conservative bound, not a
    // coordinate remap.
    let max_frequency = f64::from(lacunarity).powi(octave_count);
    let padded_max = (max_base * max_frequency) * (1.0 + 2.0_f64.powi(-18)) + 2.0;
    padded_max.is_finite() && padded_max < (1_u64 << 29) as f64
}

fn package_id_for_effect(id: &str) -> Option<&str> {
    // Classify against both the live registry and the shipped enrollment
    // table. A missing/disabled known GPU package must fail closed rather than
    // silently falling back to the legacy CPU approximation.
    let package_id = plugin_api::external_replacement_for_legacy_effect(id).unwrap_or(id);
    let gpu = plugin_api::external_effect_implementation_is_gpu(package_id).or_else(|| {
        plugin_api::shipped_gpu_effect_manifest(package_id)
            .map(|manifest| manifest.implementation.kind == GPU_EFFECT_KIND)
    })?;
    gpu.then_some(package_id)
}
pub(crate) const PRECISION_WGSL: &str = r#"
struct Params { header: vec4<u32> }
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;
struct Positive { significand: u32, exponent: i32 };

fn normalize_positive(bits: u32) -> Positive {
    let eb = (bits >> 23u) & 255u;
    var sig = bits & 0x7fffffu;
    if eb != 0u { return Positive(sig | 0x800000u, i32(eb) - 127); }
    var e = -126;
    loop { if sig >= 0x800000u { break; } sig = sig << 1u; e = e - 1; }
    return Positive(sig, e);
}

fn mul24(a: u32, b: u32) -> vec2<u32> {
    let a0 = a & 0xffffu; let a1 = a >> 16u;
    let b0 = b & 0xffffu; let b1 = b >> 16u;
    let p0 = a0 * b0; let p1 = a1 * b0; let p2 = a0 * b1; let p3 = a1 * b1;
    let mid = (p0 >> 16u) + p1 + p2;
    return vec2<u32>((p0 & 0xffffu) | (mid << 16u), p3 + (mid >> 16u));
}
fn pair_shr(a: vec2<u32>, n: u32) -> u32 {
    if n == 0u { return a.x; }
    if n < 32u { return (a.x >> n) | (a.y << (32u - n)); }
    if n < 64u { return a.y >> (n - 32u); }
    return 0u;
}
fn pair_bit(a: vec2<u32>, n: u32) -> u32 {
    if n < 32u { return (a.x >> n) & 1u; }
    if n < 64u { return (a.y >> (n - 32u)) & 1u; }
    return 0u;
}
fn pair_low_nonzero(a: vec2<u32>, n: u32) -> bool {
    if n == 0u { return false; }
    if n < 32u { return (a.x & ((1u << n) - 1u)) != 0u; }
    if n == 32u { return a.x != 0u; }
    if n < 64u { return a.x != 0u || (a.y & ((1u << (n - 32u)) - 1u)) != 0u; }
    return a.x != 0u || a.y != 0u;
}
fn rounded_pair(a: vec2<u32>, n: u32) -> u32 {
    var q = pair_shr(a, n);
    if n > 0u {
        let guard = pair_bit(a, n - 1u) != 0u;
        if guard && (pair_low_nonzero(a, n - 1u) || (q & 1u) != 0u) { q = q + 1u; }
    }
    return q;
}

// Exact IEEE binary32 multiply for finite, nonnegative values. The exact
// 48-bit product is held in two 32-bit words and rounded once, ties-to-even.
fn f32_mul_bits(ab: u32, bb: u32) -> u32 {
    if (ab & 0x7fffffffu) == 0u || (bb & 0x7fffffffu) == 0u { return 0u; }
    // Preserve the helper's existing zero classification; finite multiplication by +1 is exact.
    if bb == 0x3f800000u && ((ab >> 23u) & 255u) != 255u { return ab; }
    if ab == 0x3f800000u && ((bb >> 23u) & 255u) != 255u { return bb; }
    let a = normalize_positive(ab); let b = normalize_positive(bb);
    let product = mul24(a.significand, b.significand);
    var top: u32;
    if product.y != 0u { top = 63u - u32(countLeadingZeros(product.y)); }
    else { top = 31u - u32(countLeadingZeros(product.x)); }
    var e = a.exponent + b.exponent - 46 + i32(top);
    if e >= -126 {
        var sig = rounded_pair(product, top - 23u);
        if sig >= 0x1000000u { sig = sig >> 1u; e = e + 1; }
        if e > 127 { return 0x7f800000u; }
        return (u32(e + 127) << 23u) | (sig & 0x7fffffu);
    }
    let scale = a.exponent + b.exponent + 103;
    if scale >= 0 { return 0x00800000u; }
    let shift = u32(-scale);
    if shift > 48u { return 0u; }
    let sub = rounded_pair(product, shift);
    if sub >= 0x800000u { return 0x00800000u; }
    return sub;
}

// Exact restoring division of normalized 24-bit significands is retained as
// the bounded fallback. It computes 23 quotient bits plus an exact remainder.
fn f32_div_restoring(a: Positive, b: Positive, initial_e: i32) -> u32 {
    var e = initial_e;
    var rem: u32;
    if a.significand < b.significand {
        rem = (a.significand << 1u) - b.significand; e = e - 1;
    } else { rem = a.significand - b.significand; }
    var fraction = 0u;
    for (var i = 0u; i < 23u; i = i + 1u) {
        rem = rem << 1u; fraction = fraction << 1u;
        if rem >= b.significand { rem = rem - b.significand; fraction = fraction | 1u; }
    }
    let unrounded = 0x800000u | fraction;
    if e >= -126 {
        let doubled = rem << 1u;
        let guard = doubled >= b.significand;
        let tail = select(doubled, doubled - b.significand, guard);
        var sig = unrounded;
        if guard && (tail != 0u || (sig & 1u) != 0u) { sig = sig + 1u; }
        if sig >= 0x1000000u { sig = sig >> 1u; e = e + 1; }
        if e > 127 { return 0x7f800000u; }
        return (u32(e + 127) << 23u) | (sig & 0x7fffffu);
    }
    let shift = u32(-126 - e);
    if shift > 24u { return 0u; }
    var sub = unrounded >> shift;
    let guard = ((unrounded >> (shift - 1u)) & 1u) != 0u;
    let sticky = (unrounded & ((1u << (shift - 1u)) - 1u)) != 0u || rem != 0u;
    if guard && (sticky || (sub & 1u) != 0u) { sub = sub + 1u; }
    if sub >= 0x800000u { return 0x00800000u; }
    return sub;
}

struct DivisionFloor { quotient: u32, remainder: u32, accepted: u32 };
fn pair_compare(a: vec2<u32>, b: vec2<u32>) -> i32 {
    if a.y < b.y { return -1; }
    if a.y > b.y { return 1; }
    if a.x < b.x { return -1; }
    if a.x > b.x { return 1; }
    return 0;
}
fn pair_add_exact(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    let lo = a.x + b.x;
    let carry = select(0u, 1u, lo < a.x);
    return vec2<u32>(lo, a.y + b.y + carry);
}
fn pair_sub_exact(a: vec2<u32>, b: vec2<u32>) -> vec2<u32> {
    let borrow = select(0u, 1u, a.x < b.x);
    return vec2<u32>(a.x - b.x, a.y - b.y - borrow);
}
fn corrected_floor(numerator: vec2<u32>, divisor: u32, estimate: u32) -> DivisionFloor {
    // estimate is at most 25 bits after exponent normalization; mul24's limb
    // decomposition remains exact for this upper candidate and a 24-bit divisor.
    if estimate == 0u || estimate > 0x1fffffeu { return DivisionFloor(0u, 0u, 0u); }
    let divisor_pair = vec2<u32>(divisor, 0u);
    var q = estimate;
    var product = mul24(q, divisor);
    var corrections = 0u;
    for (var step = 0u; step < 5u; step = step + 1u) {
        if pair_compare(product, numerator) > 0 {
            if corrections == 4u || q == 0u { return DivisionFloor(0u, 0u, 0u); }
            q = q - 1u;
            product = pair_sub_exact(product, divisor_pair);
            corrections = corrections + 1u;
            continue;
        }
        let next_product = pair_add_exact(product, divisor_pair);
        if pair_compare(next_product, numerator) <= 0 {
            if corrections == 4u { return DivisionFloor(0u, 0u, 0u); }
            q = q + 1u;
            product = next_product;
            corrections = corrections + 1u;
            continue;
        }
        let remainder = pair_sub_exact(numerator, product);
        if remainder.y != 0u || remainder.x >= divisor { return DivisionFloor(0u, 0u, 0u); }
        return DivisionFloor(q, remainder.x, 1u);
    }
    return DivisionFloor(0u, 0u, 0u);
}
fn pack_division_floor(e_in: i32, q_in: u32, remainder: u32, divisor: u32) -> u32 {
    var e = e_in;
    if e >= -126 {
        let doubled = remainder << 1u;
        let guard = doubled >= divisor;
        let tail = select(doubled, doubled - divisor, guard);
        var sig = q_in;
        if guard && (tail != 0u || (sig & 1u) != 0u) { sig = sig + 1u; }
        if sig >= 0x1000000u { sig = sig >> 1u; e = e + 1; }
        if e > 127 { return 0x7f800000u; }
        return (u32(e + 127) << 23u) | (sig & 0x7fffffu);
    }
    let shift = u32(-126 - e);
    if shift > 24u { return 0u; }
    var sub = q_in >> shift;
    let guard = ((q_in >> (shift - 1u)) & 1u) != 0u;
    let sticky = (q_in & ((1u << (shift - 1u)) - 1u)) != 0u || remainder != 0u;
    if guard && (sticky || (sub & 1u) != 0u) { sub = sub + 1u; }
    if sub >= 0x800000u { return 0x00800000u; }
    return sub;
}
fn f32_div_bits(ab: u32, bb: u32) -> u32 {
    if (ab & 0x7fffffffu) == 0u { return 0u; }
    // Preserve nonfinite inputs on the exact path; finite division by +1 is bit-identical.
    if bb == 0x3f800000u && ((ab >> 23u) & 255u) != 255u { return ab; }
    let a = normalize_positive(ab); let b = normalize_positive(bb);
    let base_e = a.exponent - b.exponent;
    var e = base_e;
    let above_one = a.significand >= b.significand;
    if !above_one { e = e - 1; }

    // Estimate only from exact normalized [1,2) operands, so this division
    // cannot overflow or underflow even when the true result is subnormal.
    let a_normalized = bitcast<f32>(0x3f800000u | (a.significand & 0x7fffffu));
    let b_normalized = bitcast<f32>(0x3f800000u | (b.significand & 0x7fffffu));
    let estimate_bits = bitcast<u32>(a_normalized / b_normalized);
    let estimate_exp_bits = (estimate_bits >> 23u) & 255u;
    let target_exp = select(-1, 0, above_one);
    if e >= -126 && (estimate_bits & 0x80000000u) == 0u && estimate_exp_bits != 0u
        && estimate_exp_bits != 255u {
        let estimate_exp = i32(estimate_exp_bits) - 127;
        let exp_delta = estimate_exp - target_exp;
        if exp_delta >= -1 && exp_delta <= 1 {
            let estimate_sig = (estimate_bits & 0x7fffffu) | 0x800000u;
            var q_estimate = estimate_sig;
            if exp_delta > 0 { q_estimate = q_estimate << u32(exp_delta); }
            else if exp_delta < 0 { q_estimate = q_estimate >> u32(-exp_delta); }
            let numerator_shift = select(24u, 23u, above_one);
            let numerator = vec2<u32>(a.significand << numerator_shift, a.significand >> (32u - numerator_shift));
            let corrected = corrected_floor(numerator, b.significand, q_estimate);
            if corrected.accepted != 0u {
                return pack_division_floor(e, corrected.quotient, corrected.remainder, b.significand);
            }
        }
    }
    return f32_div_restoring(a, b, base_e);
}

// Rust f32::round(): nearest integer, halfway cases away from zero. Inputs
// here are nonnegative and <= 65535, so the result fits u32.
fn round_positive_away(bits: u32) -> u32 {
    let eb = (bits >> 23u) & 255u;
    if eb == 0u { return 0u; }
    let e = i32(eb) - 127;
    if e < -1 { return 0u; }
    let sig = (bits & 0x7fffffu) | 0x800000u;
    if e == -1 { return 1u; }
    if e >= 23 { return sig << u32(e - 23); }
    let shift = u32(23 - e);
    let whole = sig >> shift;
    let guard = (sig >> (shift - 1u)) & 1u;
    return whole + guard;
}

fn is_nan_bits(bits: u32) -> bool { return (bits & 0x7f800000u) == 0x7f800000u && (bits & 0x007fffffu) != 0u; }
fn quiet_nan(bits: u32) -> u32 { return bits | 0x00400000u; }
// Exact nearest-even f32(code / levels) for the only two precision levels.
// Integer quotient/remainder avoids per-code float division. Endpoints are exact.
fn code_over_255(code: u32) -> u32 {
    if code == 0u { return 0u; }
    if code >= 255u { return 0x3f800000u; }
    let top = 31u - u32(countLeadingZeros(code));
    let exponent = i32(top) - 8;
    let numerator = code << (31u - top);
    var significand = numerator / 255u;
    let remainder = numerator - significand * 255u;
    let twice_remainder = remainder * 2u;
    if twice_remainder > 255u || (twice_remainder == 255u && (significand & 1u) != 0u) {
        significand = significand + 1u;
    }
    var packed_exponent = exponent;
    if significand >= 0x1000000u {
        significand = significand >> 1u;
        packed_exponent = packed_exponent + 1;
    }
    return (u32(packed_exponent + 127) << 23u) | (significand & 0x7fffffu);
}

fn code_over_65535(code: u32) -> u32 {
    if code == 0u { return 0u; }
    if code >= 65535u { return 0x3f800000u; }
    let top = 31u - u32(countLeadingZeros(code));
    let exponent = i32(top) - 16;
    let shift = 39u - top;
    var numerator_low = 0u;
    var numerator_high = 0u;
    if shift < 32u {
        numerator_low = code << shift;
        numerator_high = code >> (32u - shift);
    } else {
        numerator_high = code << (shift - 32u);
    }

    // Long division in base 2^16. Each intermediate fits its declared word:
    // numerator_high <= 255, upper_prefix <= 2^24-1, and lower_word < 2^32.
    let upper_prefix = (numerator_high << 16u) | (numerator_low >> 16u);
    let quotient_high = upper_prefix / 65535u;
    let remainder_high = upper_prefix - quotient_high * 65535u;
    let lower_word = (remainder_high << 16u) | (numerator_low & 0xffffu);
    let quotient_low = lower_word / 65535u;
    let remainder = lower_word - quotient_low * 65535u;
    var significand = (quotient_high << 16u) | quotient_low;
    let twice_remainder = remainder * 2u;
    if twice_remainder > 65535u || (twice_remainder == 65535u && (significand & 1u) != 0u) {
        significand = significand + 1u;
    }
    var packed_exponent = exponent;
    if significand >= 0x1000000u {
        significand = significand >> 1u;
        packed_exponent = packed_exponent + 1;
    }
    return (u32(packed_exponent + 127) << 23u) | (significand & 0x7fffffu);
}

fn code_over_levels(code: u32, levels: u32) -> u32 {
    if levels == 255u { return code_over_255(code); }
    return code_over_65535(code);
}

// Exact binary32 value*levels followed by Rust's positive f32::round().
// The input is finite, nonnegative and <=1; levels is exactly 255 or 65535.
// The product of the normalized 24-bit significand and the 16-bit integer is
// at most 40 bits. Pack that exact integer product to binary32 (ties-even),
// then use the existing half-away integer conversion. This avoids four general
// exact-float multiplies per pixel without changing the CPU operation tree.
fn scaled_unit_code(value_bits: u32, levels: u32) -> u32 {
    if (value_bits & 0x7fffffffu) == 0u { return 0u; }
    let value = normalize_positive(value_bits);
    var product: vec2<u32>;
    if levels == 255u {
        product = vec2<u32>((value.significand << 8u) - value.significand, 0u);
    } else {
        let low = value.significand << 16u;
        let high = value.significand >> 16u;
        let borrow = select(0u, 1u, low < value.significand);
        product = vec2<u32>(low - value.significand, high - borrow);
    }
    var top: u32;
    if product.y != 0u { top = 63u - u32(countLeadingZeros(product.y)); }
    else { top = 31u - u32(countLeadingZeros(product.x)); }
    var exponent = value.exponent - 23 + i32(top);
    var product_bits: u32;
    if exponent >= -126 {
        var significand = rounded_pair(product, top - 23u);
        if significand >= 0x1000000u {
            significand = significand >> 1u;
            exponent = exponent + 1;
        }
        product_bits = (u32(exponent + 127) << 23u) | (significand & 0x7fffffu);
    } else {
        let subnormal_shift = u32(-(value.exponent + 126));
        let subnormal = rounded_pair(product, subnormal_shift);
        product_bits = select(subnormal, 0x00800000u, subnormal >= 0x800000u);
    }
    return round_positive_away(product_bits);
}

struct CertifiedDivisionCode { code: u32, accepted: bool };
struct CertifiedUnitCode { code: u32, accepted: bool };

// WGSL multiplication is correctly rounded but does not prescribe its direction.
// Enclose either permitted product and the CPU's ties-to-even product in adjacent
// positive-normal f32 values, then accept only if all three map to the same
// Rust round-away-from-zero quantized code.
fn certified_unit_code(value_bits: u32, levels: u32) -> CertifiedUnitCode {
    if value_bits < 0x00800000u || value_bits > 0x3f800000u {
        return CertifiedUnitCode(0u, false);
    }
    let level_value = select(255.0, 65535.0, levels == 65535u);
    let product_bits = bitcast<u32>(bitcast<f32>(value_bits) * level_value);
    let product_exp = (product_bits >> 23u) & 255u;
    if (product_bits & 0x80000000u) != 0u || product_exp == 0u || product_exp == 255u {
        return CertifiedUnitCode(0u, false);
    }
    let lower_code = round_positive_away(product_bits - 1u);
    let middle_code = round_positive_away(product_bits);
    let upper_code = round_positive_away(product_bits + 1u);
    if lower_code == middle_code && middle_code == upper_code {
        return CertifiedUnitCode(middle_code, true);
    }
    return CertifiedUnitCode(0u, false);
}

// The WGSL quotient is only an estimate. For normal finite operands and a
// normal finite estimate, the specification bounds division error by 2.5 ULP.
// Eight adjacent positive-f32 steps enclose the correctly rounded CPU quotient
// across one binade boundary; ambiguous code intervals use exact v9 fallback.
fn certified_division_code(numerator_bits: u32, denominator_bits: u32, levels: u32) -> CertifiedDivisionCode {
    let numerator_exp = (numerator_bits >> 23u) & 255u;
    let denominator_exp = (denominator_bits >> 23u) & 255u;
    if numerator_exp == 0u || numerator_exp == 255u || denominator_exp == 0u || denominator_exp == 255u {
        return CertifiedDivisionCode(0u, false);
    }
    // A biased-exponent gap of at least -125 guarantees the exact positive
    // quotient is normal. Smaller ratios retain the v9 software path, avoiding
    // WGSL's permitted subnormal flush behavior even if an estimate is nonzero.
    if i32(numerator_exp) - i32(denominator_exp) < -125 {
        return CertifiedDivisionCode(0u, false);
    }
    let estimate_bits = bitcast<u32>(bitcast<f32>(numerator_bits) / bitcast<f32>(denominator_bits));
    let estimate_exp = (estimate_bits >> 23u) & 255u;
    // Inputs are positive magnitudes, and the exact ratio is below one. Reject
    // flushed, nonfinite, negative, or implausibly out-of-range estimates.
    if (estimate_bits & 0x80000000u) != 0u || estimate_exp == 0u || estimate_exp == 255u
        || estimate_bits > 0x3f800008u {
        return CertifiedDivisionCode(0u, false);
    }
    var lower_bits = 0u;
    if estimate_bits > 8u { lower_bits = estimate_bits - 8u; }
    if lower_bits < 0x00800000u || lower_bits > 0x3f800000u {
        return CertifiedDivisionCode(0u, false);
    }
    let upper_bits = min(estimate_bits + 8u, 0x3f800000u);
    let lower = certified_unit_code(lower_bits, levels);
    let upper = certified_unit_code(upper_bits, levels);
    if lower.accepted && upper.accepted && lower.code == upper.code {
        return CertifiedDivisionCode(lower.code, true);
    }
    return CertifiedDivisionCode(0u, false);
}

fn quantize(value: vec4<f32>, levels: u32) -> vec4<f32> {
    let input_alpha = bitcast<u32>(value.a);
    if is_nan_bits(input_alpha) {
        let nan_alpha = bitcast<f32>(quiet_nan(input_alpha));
        return vec4<f32>(nan_alpha, nan_alpha, nan_alpha, nan_alpha);
    }
    var alpha_bits = input_alpha;
    if (alpha_bits & 0x7f800000u) == 0x7f800000u {
        if (alpha_bits & 0x80000000u) != 0u { alpha_bits = 0u; } else { alpha_bits = 0x3f800000u; }
    } else if (alpha_bits & 0x80000000u) != 0u && (alpha_bits & 0x7fffffffu) != 0u { alpha_bits = 0u; }
    else if (alpha_bits & 0x80000000u) == 0u && (alpha_bits & 0x7fffffffu) > 0x3f800000u { alpha_bits = 0x3f800000u; }

    let alpha_code = scaled_unit_code(alpha_bits & 0x7fffffffu, levels);
    var alpha_unit_bits = code_over_levels(alpha_code, levels);
    if alpha_bits == 0x80000000u { alpha_unit_bits = 0x80000000u; }
    let alpha_unit = bitcast<f32>(alpha_unit_bits);
    var result = vec4<f32>(0.0, 0.0, 0.0, alpha_unit);
    for (var channel = 0u; channel < 3u; channel = channel + 1u) {
        let channel_bits = bitcast<u32>(value[channel]);
        var code = 0u;
        var channel_nan = false;
        if alpha_bits != 0u && alpha_bits != 0x80000000u {
            let channel_magnitude = channel_bits & 0x7fffffffu;
            if is_nan_bits(channel_bits) { channel_nan = true; }
            else if (channel_bits & 0x80000000u) == 0u && channel_magnitude >= alpha_bits { code = levels; }
            else if (channel_bits & 0x80000000u) == 0u && channel_magnitude != 0u {
                let certified = certified_division_code(channel_magnitude, alpha_bits, levels);
                if certified.accepted {
                    code = certified.code;
                } else {
                    let straight = f32_div_bits(channel_magnitude, alpha_bits);
                    code = scaled_unit_code(min(straight, 0x3f800000u), levels);
                }
            }
        }
        if channel_nan {
            result[channel] = bitcast<f32>(quiet_nan(channel_bits));
        } else {
            let unit_bits = code_over_levels(code, levels);
            // Both operands are quantized code/levels values in [0, 1]. For 8/16 bpc,
            // each smallest nonzero operand is > 2^-17, so their product > 2^-34 > 2^-126; no
            // subnormal or nonfinite product reaches this correctly-rounded f32 multiply.
            var output_bits = bitcast<u32>(bitcast<f32>(unit_bits) * bitcast<f32>(alpha_unit_bits & 0x7fffffffu));
            if unit_bits == 0u && (alpha_bits & 0x80000000u) != 0u { output_bits = 0x80000000u; }
            if channel_bits == 0x80000000u && alpha_bits != 0u && alpha_bits != 0x80000000u { output_bits = 0x80000000u; }
            result[channel] = bitcast<f32>(output_bits);
        }
    }
    return result;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let width = params.header.x; let height = params.header.y;
    if gid.x >= width || gid.y >= height { return; }
    let value = textureLoad(source, vec2<i32>(gid.xy), 0);
    let levels = select(65535u, 255u, params.header.z == 8u);
    textureStore(destination, vec2<i32>(gid.xy), quantize(value, levels));
}
"#;

#[derive(Debug, Clone, serde::Serialize)]
pub struct GpuEffectReport {
    pub effects: Vec<String>,
    /// Actual per-effect route selected after exact package/parameter preflight.
    /// Kept parallel to `effects` for worker diagnostics and route verification.
    pub routes: Vec<String>,
    /// Pixel extent of the resident frame consumed by this stage.
    pub width: u32,
    pub height: u32,
    /// Physical GPU effect compute passes dispatched, including internal certification/correction dispatches.
    pub effect_passes: u32,
    /// Host-owned precision boundary passes between effects (zero at 32 bpc).
    pub precision_passes: u32,
    pub upload_bytes: u64,
    pub readback_bytes: u64,
    /// False for resident-frame calls that only submit GPU work.
    pub completion_waited: bool,
    /// Host wall time through completion for wrappers, or through submission
    /// for resident-frame calls. Hardware timestamps are not collected.
    pub elapsed_ms: f64,
    pub adapter: String,
    /// Logical RGBA32F owned-result copy bytes; zero when fused into canvas.
    pub result_copy_bytes: u64,
    pub terminal_blend_submitted: bool,
    pub terminal_blend_validated: bool,
    pub terminal_blend_device_healthy: bool,
    pub terminal_blend_committed: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct GpuTerminalFusionEvent {
    pub width: u32,
    pub height: u32,
    pub precision: String,
    pub zero_alpha_variant: bool,
    pub attempted: bool,
    pub submitted: bool,
    pub validation_clean: bool,
    pub device_healthy: bool,
    pub canvas_committed: bool,
    pub logical_result_copy_bytes: u64,
}

#[cfg(test)]
thread_local! {
    static CANCEL_TERMINAL_AFTER_SUBMIT_FOR_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    static FORCE_FULLWIDE_TURBULENCE_FOR_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    static FORCE_TURBULENCE_CACHE_FOR_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn force_turbulence_cache_for_test() -> bool {
    #[cfg(test)]
    {
        FORCE_TURBULENCE_CACHE_FOR_TEST.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        false
    }
}

fn force_fullwide_turbulence_for_test() -> bool {
    #[cfg(test)]
    {
        FORCE_FULLWIDE_TURBULENCE_FOR_TEST.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        false
    }
}

#[cfg(test)]
thread_local! {
    static FORCE_LEGACY_RESULT_COPY_FOR_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    static FORCE_WAVE_RESULT_FRAME_FOR_TEST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn wave_terminal_route_enabled() -> bool {
    #[cfg(test)]
    {
        !FORCE_WAVE_RESULT_FRAME_FOR_TEST.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        true
    }
}

thread_local! {
    static REPORTS: std::cell::RefCell<Vec<GpuEffectReport>> =
        const { std::cell::RefCell::new(Vec::new()) };
    static TERMINAL_FUSION_EVENTS: std::cell::RefCell<Vec<GpuTerminalFusionEvent>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Clear process-local effect-stage diagnostics before a new preview/export.
pub fn clear_reports() {
    REPORTS.with(|reports| reports.borrow_mut().clear());
    TERMINAL_FUSION_EVENTS.with(|events| events.borrow_mut().clear());
}

pub fn take_terminal_fusion_events() -> Vec<GpuTerminalFusionEvent> {
    TERMINAL_FUSION_EVENTS.with(|events| std::mem::take(&mut *events.borrow_mut()))
}

fn record_terminal_event(event: GpuTerminalFusionEvent) {
    TERMINAL_FUSION_EVENTS.with(|events| {
        let mut events = events.borrow_mut();
        if events.len() == 256 {
            events.remove(0);
        }
        events.push(event);
    });
}

fn update_latest_terminal_event(
    width: u32,
    height: u32,
    update: impl FnOnce(&mut GpuTerminalFusionEvent),
) {
    TERMINAL_FUSION_EVENTS.with(|events| {
        if let Some(event) = events
            .borrow_mut()
            .iter_mut()
            .rev()
            .find(|event| event.width == width && event.height == height && event.attempted)
        {
            update(event);
        }
    });
}

/// Take dispatch reports recorded by the most recent caller-owned render.
pub fn take_reports() -> Vec<GpuEffectReport> {
    REPORTS.with(|reports| std::mem::take(&mut *reports.borrow_mut()))
}

pub(crate) fn record_report(report: &GpuEffectReport) {
    REPORTS.with(|reports| {
        let mut reports = reports.borrow_mut();
        if reports.len() < 256 {
            reports.push(report.clone());
        }
    });
}

#[derive(Hash, Eq, PartialEq)]
struct PipelineKey {
    id: String,
    shader: String,
    entry_points: Vec<String>,
}

fn route_is_fullwide(route: &PreparedRoute) -> bool {
    matches!(route, PreparedRoute::FullwideTurbulence(_))
}

fn route_is_q53(route: &PreparedRoute) -> bool {
    matches!(route, PreparedRoute::Q53Hybrid(_))
}

fn report_route(effect: &PreparedEffect) -> String {
    if route_is_q53(&effect.route) {
        match &effect.route {
            PreparedRoute::Q53Hybrid(route) if route.horizontal_layout.is_some() => {
                "q53_hybrid_horizontal_cache".to_owned()
            }
            _ => "q53_hybrid".to_owned(),
        }
    } else if route_is_fullwide(&effect.route) {
        "fullwide_turbulence".to_owned()
    } else if effect.fusion_fixed_q34_turbulence {
        "fixed_q30_34".to_owned()
    } else if effect.id == crate::effects::EYEDROPPER_FILL_ID && effect.prepare_extent.is_some() {
        "eyedropper_sample".to_owned()
    } else if effect.prepare_extent.is_some() {
        "turbulence_cache".to_owned()
    } else {
        "gpu_package".to_owned()
    }
}

fn take_terminal_scope_error(
    device: &wgpu::Device,
    scope: &mut Option<wgpu::ErrorScopeGuard>,
) -> Option<String> {
    let scope = scope.take()?;
    match crate::fullwide_gpu_runtime::pop_validation_scope_bounded(device, scope) {
        Ok(Some(problem)) => Some(problem.to_string()),
        Ok(None) => None,
        Err(problem) => Some(problem),
    }
}

struct PreparedQ53Turbulence {
    params: crate::fullwide_turbulence::WideParams,
    uniform: crate::q53_hybrid_runtime::Q53Uniform,
    horizontal_layout: Option<crate::q53_horizontal_cache::Q53HorizontalCacheLayout>,
    reservation: Option<crate::gpu_context::TransientReservation>,
}

#[expect(
    clippy::large_enum_variant,
    reason = "FullwideTurbulence stores the validated uniform payload directly to avoid per-frame allocation."
)]
enum PreparedRoute {
    Package,
    FullwideTurbulence(crate::fullwide_turbulence::WideParams),
    Q53Hybrid(Box<PreparedQ53Turbulence>),
}

struct PreparedEffect {
    id: String,
    route: PreparedRoute,
    pipelines: Vec<std::sync::Arc<wgpu::ComputePipeline>>,
    parameter_count: u32,
    values: [f32; MAX_PARAMETERS],
    /// Original descriptor pipeline indices selected by the exact planner.
    stage_plan: Vec<usize>,
    /// Created only for an opted-in job-cache lookup and then reused for the
    /// actual dispatch after a miss.
    cache_uniform_words: Option<Vec<std::sync::Arc<[u32]>>>,
    /// Atlas extent used only by the exact shipped turbulence prepare pass.
    prepare_extent: Option<(u32, u32)>,
    /// The exact shipped Source Composite shader reads the chain input at binding 3.
    reads_stack_source: bool,
    uses_histogram: bool,
    /// Exact loaded-source admissions for optional physical dispatch fusion.
    fusion_regular_turbulence: bool,
    fusion_zero_alpha_turbulence: bool,
    fusion_fixed_q34_turbulence: bool,
    fusion_exact_hue: bool,
    fusion_exact_wave: bool,
    exact_working_color: bool,
    terminal_wave_pipeline: Option<std::sync::Arc<wgpu::ComputePipeline>>,
}

struct PhysicalFusionPair {
    first_index: usize,
    second_index: usize,
    pipeline: std::sync::Arc<wgpu::ComputePipeline>,
    terminal_pipeline: Option<std::sync::Arc<wgpu::ComputePipeline>>,
    zero_alpha_variant: bool,
    precision: TurbulencePrecision,
}

pub(crate) struct TerminalBlendTarget {
    pub(crate) context: std::sync::Arc<crate::gpu_context::GpuContext>,
    pub(crate) backdrop: std::sync::Arc<wgpu::Texture>,
    pub(crate) output: std::sync::Arc<wgpu::Texture>,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) blend_mode: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TerminalOperation {
    TurbulenceHue { fusion_index: usize },
    ShippedWave { effect_index: usize },
}

/// Opaque result of validating the complete chain and resolving each shader,
/// pipeline, and actual selected stage plan. Only `process_frame` constructs
/// this token after every effect has passed schema validation and setup.
pub(crate) struct ValidatedEffectChain {
    input_lease: Option<GpuFrame>,
    context_identity: usize,
    texture_identity: usize,
    width: u32,
    height: u32,
    hdr: bool,
    depth: u32,
    time: crate::document::Time,
    started: Instant,
    /// Preserve the caller-visible report contract: reports list the original
    /// serialized effect kinds, even when a legacy ID resolves to a plugin.
    reported_effects: Vec<String>,
    prepared: Vec<PreparedEffect>,
    /// Physical plan is separate from logical effects and cache identities.
    physical_fusions: Vec<PhysicalFusionPair>,
    cache_effects: Option<std::sync::Arc<[crate::gpu_frame_cse::ResolvedEffectKey]>>,
    turbulence_domain: Option<TurbulenceDomain>,
}

pub(crate) fn validated_chain_is_terminal_wave(
    chain: &ValidatedEffectChain,
    blend_mode: u32,
) -> bool {
    wave_terminal_route_enabled()
        && blend_mode == 0
        && chain.depth == 32
        && chain.prepared.len() == 1
        && chain.prepared[0].fusion_exact_wave
        && chain.prepared[0].stage_plan.as_slice() == [0]
}

impl ValidatedEffectChain {
    pub(crate) fn cache_effects(
        &self,
    ) -> Option<&std::sync::Arc<[crate::gpu_frame_cse::ResolvedEffectKey]>> {
        self.cache_effects.as_ref()
    }

    pub(crate) fn input_cse_fields(
        &self,
    ) -> (usize, usize, crate::document::Time, u32, u32, u8, bool) {
        (
            self.context_identity,
            self.texture_identity,
            self.time,
            self.width,
            self.height,
            self.depth as u8,
            self.hdr,
        )
    }

    fn matches_input(&self, image: &GpuFrame, hdr: bool, depth: u32) -> bool {
        self.context_identity == std::sync::Arc::as_ptr(&image.context()) as usize
            && self.texture_identity == std::sync::Arc::as_ptr(&image.texture_arc()) as usize
            && self.width == image.width()
            && self.height == image.height()
            && self.time == image.time()
            && image.role().is_color()
            && self.depth == depth
            && self.depth == image.depth() as u32
            && self.hdr == hdr
            && self.hdr == image.hdr()
    }
}

const TURBULENCE_CACHE_OCTAVES: usize = 4;
const TURBULENCE_CACHE_MIN_PIXELS: u64 = 3840 * 2160;
const TURBULENCE_CACHE_LAYOUT_START: usize = 11;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TurbulenceOctaveBounds {
    origin_x: i32,
    origin_y: i32,
    width: u32,
    height: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TurbulenceCacheLayout {
    atlas_width: u32,
    atlas_height: u32,
    octaves: [TurbulenceOctaveBounds; TURBULENCE_CACHE_OCTAVES],
}

/// Return conservative per-octave lattice rectangles for the shipped cache
/// shader. The L1 rotation bound does not depend on host/GPU trig agreement;
/// a numerical margin covers the bounded f32 operations in the WGSL transform.
fn turbulence_cache_layout(
    width: u32,
    height: u32,
    time_seconds: f32,
    values: &[f32; MAX_PARAMETERS],
) -> Option<TurbulenceCacheLayout> {
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return None;
    }
    let scale = values[1];
    let offset_x = values[2];
    let offset_y = values[3];
    let speed = values[5];
    let phase = values[6];
    let octave_count = values[8];
    let lacunarity = values[9];
    if ![
        scale,
        offset_x,
        offset_y,
        speed,
        phase,
        octave_count,
        lacunarity,
        time_seconds,
    ]
    .into_iter()
    .all(f32::is_finite)
        || scale <= 0.0
        || !(1.0..=4.0).contains(&lacunarity)
        || octave_count < 1.0
        || octave_count > TURBULENCE_CACHE_OCTAVES as f32
        || octave_count.fract() != 0.0
    {
        return None;
    }
    let count = octave_count as usize;
    let half_width = width as f32 * 0.5;
    let half_height = height as f32 * 0.5;
    let shift_x = (half_width + offset_x) / scale + time_seconds * speed + phase;
    let shift_y = (half_height + offset_y) / scale;
    if !shift_x.is_finite() || !shift_y.is_finite() {
        return None;
    }
    let mut frequency = 1.0f32;
    let mut octaves = [TurbulenceOctaveBounds {
        origin_x: 0,
        origin_y: 0,
        width: 0,
        height: 0,
    }; TURBULENCE_CACHE_OCTAVES];
    let mut atlas_width = 0u32;
    let mut atlas_height = 0u32;
    for bounds in octaves.iter_mut().take(count) {
        let center_x = shift_x * frequency;
        let center_y = shift_y * frequency;
        let radius = ((width as f64 + height as f64) * 0.5 / scale as f64) * frequency as f64;
        let magnitude = center_x.abs() as f64 + center_y.abs() as f64 + radius + 1.0;
        let margin = 4.0 + magnitude * (32.0 * f32::EPSILON as f64);
        let low_x = (center_x as f64 - radius - margin).floor() - 2.0;
        let low_y = (center_y as f64 - radius - margin).floor() - 2.0;
        let high_x = (center_x as f64 + radius + margin).floor() + 1.0;
        let high_y = (center_y as f64 + radius + margin).floor() + 1.0;
        // Keep integer origins exactly representable in the uniform's f32 slots
        // and leave room for the +1 interpolation corner.
        const MAX_EXACT_ORIGIN: f64 = (1u32 << 22) as f64;
        if [low_x, low_y, high_x, high_y]
            .into_iter()
            .any(|bound| !bound.is_finite() || bound.abs() > MAX_EXACT_ORIGIN)
        {
            return None;
        }
        let origin_x = low_x as i32;
        let origin_y = low_y as i32;
        let octave_width = (high_x as i64 - origin_x as i64 + 1) as u32;
        let octave_height = (high_y as i64 - origin_y as i64 + 1) as u32;
        if octave_width == 0 || octave_height == 0 || octave_width > width || octave_height > height
        {
            return None;
        }
        *bounds = TurbulenceOctaveBounds {
            origin_x,
            origin_y,
            width: octave_width,
            height: octave_height,
        };
        atlas_width = atlas_width.max(octave_width);
        atlas_height = atlas_height.max(octave_height);
        frequency *= lacunarity;
        if !frequency.is_finite() {
            return None;
        }
    }
    Some(TurbulenceCacheLayout {
        atlas_width,
        atlas_height,
        octaves,
    })
}

fn is_exact_turbulence_cache_package(plugin: &RegisteredPlugin, shader: &str) -> bool {
    plugin.manifest.id == TURBULENCE_NOISE_ID
        && shader == TURBULENCE_SHADER
        && serde_json::from_slice::<plugin_api::EffectPluginManifest>(TURBULENCE_MANIFEST)
            .is_ok_and(|expected| plugin.manifest == expected)
}

fn use_exact_turbulence_cache_route(
    width: u32,
    height: u32,
    depth: u32,
    values: &[f32; MAX_PARAMETERS],
) -> bool {
    depth == 32
        && u64::from(width) * u64::from(height) >= TURBULENCE_CACHE_MIN_PIXELS
        && values[8] == TURBULENCE_CACHE_OCTAVES as f32
}

fn enable_exact_turbulence_cache(
    width: u32,
    height: u32,
    time_seconds: f32,
    values: &mut [f32; MAX_PARAMETERS],
) -> Option<TurbulenceCacheLayout> {
    // Four-octave layouts are the only cache route with a measured gain.
    // Other valid inputs retain the frozen one-pass GPU pipeline without
    // spending time constructing a cache envelope they will not use.
    if values[8] != 4.0 {
        return None;
    }
    let layout = turbulence_cache_layout(width, height, time_seconds, values)?;
    values[TURBULENCE_CACHE_LAYOUT_START] = 1.0;
    values[12] = layout.atlas_width as f32;
    values[13] = layout.atlas_height as f32;
    for (index, bounds) in layout.octaves.iter().enumerate() {
        values[14 + index] = bounds.origin_x as f32;
        values[18 + index] = bounds.origin_y as f32;
        values[22 + index] = bounds.width as f32;
        values[26 + index] = bounds.height as f32;
    }
    Some(layout)
}

fn legacy_turbulence_direct_plugin(plugin: &RegisteredPlugin) -> Option<RegisteredPlugin> {
    if !is_exact_turbulence_cache_package(plugin, TURBULENCE_SHADER) {
        return None;
    }
    let legacy_manifest =
        serde_json::from_slice::<plugin_api::EffectPluginManifest>(TURBULENCE_LEGACY_MANIFEST)
            .ok()?;
    let current_manifest =
        serde_json::from_slice::<plugin_api::EffectPluginManifest>(TURBULENCE_MANIFEST).ok()?;
    let mut expected_legacy = current_manifest;
    expected_legacy.gpu.as_mut()?.passes = vec!["main".to_owned()];
    if plugin.manifest.id != TURBULENCE_NOISE_ID
        || expected_legacy != legacy_manifest
        || plugin.manifest.parameters != legacy_manifest.parameters
    {
        return None;
    }
    Some(RegisteredPlugin {
        manifest_path: plugin.manifest_path.clone(),
        manifest: legacy_manifest,
    })
}

fn is_exact_shipped_wave(plugin: &RegisteredPlugin, shader: &str) -> bool {
    if plugin.manifest.id != "com.aetherflow.builtin.wave-distort" || shader != WAVE_SHADER {
        return false;
    }
    serde_json::from_slice::<plugin_api::EffectPluginManifest>(WAVE_MANIFEST)
        .is_ok_and(|expected| plugin.manifest == expected)
}

fn is_exact_shipped_hue(plugin: &RegisteredPlugin, shader: &str) -> bool {
    if plugin.manifest.id != plugin_api::BUILTIN_HUE_ID || shader != HUE_SHADER {
        return false;
    }
    serde_json::from_slice::<plugin_api::EffectPluginManifest>(HUE_MANIFEST)
        .is_ok_and(|expected| plugin.manifest == expected)
}

fn turbulence_cache_suppresses_fusion(
    precision: TurbulencePrecision,
    width: u32,
    height: u32,
    depth: u32,
    values: &[f32; MAX_PARAMETERS],
) -> bool {
    // The legacy cache predicate is relevant only when the selected route is
    // actually LegacyF32. Q34 direct has no cache layout; Q34 atlas is already
    // excluded independently by `prepare_extent.is_some()`.
    precision == TurbulencePrecision::LegacyF32
        && use_exact_turbulence_cache_route(width, height, depth, values)
}

fn turbulence_hue_fusion_route_eligible(
    depth: u32,
    cache_eligible: bool,
    has_cache_layout: bool,
    exact_turbulence_variant: bool,
    exact_hue: bool,
) -> bool {
    depth == 32 && !cache_eligible && !has_cache_layout && exact_turbulence_variant && exact_hue
}

fn pack_write_on_path(
    effect: &crate::document::Effect,
    time: crate::document::Time,
    resolved: &std::collections::BTreeMap<String, f64>,
    values: &mut [f32; MAX_PARAMETERS],
) -> Result<()> {
    use crate::document::Time;
    const MAX_POINTS: usize = 64;
    let current = time.seconds();
    if current < 0.0 || resolved["size"] <= 0.0 {
        return Ok(());
    }
    let lifetime = resolved["length"];
    let start = if lifetime > 0.0 {
        (current - lifetime).max(0.0)
    } else {
        0.0
    };
    let spacing = resolved["spacing"];
    let count = (((current - start) / spacing).ceil() as usize)
        .saturating_add(1)
        .min(MAX_POINTS);
    let mut low = [f32::INFINITY; 2];
    let mut high = [f32::NEG_INFINITY; 2];
    for index in 0..count {
        let at = if index + 1 == count {
            time
        } else {
            let progress = index as f64 / count.saturating_sub(1).max(1) as f64;
            let sample = start + (current - start) * progress;
            Time::new((sample * 1_000_000.0).round() as i64, 1_000_000)?
        };
        let position = if effect.animation.is_empty() && effect.expressions.is_empty() {
            [resolved["brush_x"], resolved["brush_y"]]
        } else {
            let sample = crate::effects::animated(effect, at);
            [
                crate::effects::parameter(&sample, "brush_x"),
                crate::effects::parameter(&sample, "brush_y"),
            ]
        };
        for axis in 0..2 {
            let coordinate = position[axis].clamp(-2.0, 3.0) as f32;
            low[axis] = low[axis].min(coordinate);
            high[axis] = high[axis].max(coordinate);
            values[40 + 2 * index + axis] = coordinate;
        }
    }
    values[32] = count as f32;
    values[33..35].copy_from_slice(&low);
    values[35..37].copy_from_slice(&high);
    Ok(())
}

fn effect_uniform_words(
    width: u32,
    height: u32,
    hdr: bool,
    parameter_count: u32,
    time_seconds: f32,
    original_stage_index: usize,
    values: &[f32; MAX_PARAMETERS],
) -> Vec<u32> {
    let mut words = Vec::with_capacity(8 + MAX_PARAMETERS);
    words.extend([
        width,
        height,
        u32::from(hdr),
        parameter_count,
        time_seconds.to_bits(),
        original_stage_index as u32,
        0,
        0,
    ]);
    words.extend(values.iter().map(|value| value.to_bits()));
    words
}

struct FrameResources {
    current: std::sync::Arc<wgpu::Texture>,
    alternate: std::sync::Arc<wgpu::Texture>,
    original: std::sync::Arc<wgpu::Texture>,
}

impl FrameResources {
    fn new(gpu: &crate::gpu::Gpu, width: u32, height: u32) -> Result<Self> {
        let limits = gpu.device.limits();
        let bytes = (width as u64)
            .checked_mul(height as u64)
            .and_then(|n| n.checked_mul(16))
            .filter(|n| *n <= MAX_IMAGE_BYTES)
            .ok_or_else(|| error("LIMIT_EXCEEDED", "gpu-effects", "image exceeds GPU limit"))?;
        if width == 0
            || height == 0
            || width > limits.max_texture_dimension_2d
            || height > limits.max_texture_dimension_2d
        {
            return Err(error(
                "LIMIT_EXCEEDED",
                "gpu-effects",
                "image dimensions exceed GPU limits",
            ));
        }
        let _ = bytes;
        Ok(Self {
            current: std::sync::Arc::new(create_frame_texture(
                &gpu.context,
                width,
                height,
                "External effect input/current",
            )),
            alternate: std::sync::Arc::new(create_frame_texture(
                &gpu.context,
                width,
                height,
                "External effect ping-pong",
            )),
            original: std::sync::Arc::new(create_frame_texture(
                &gpu.context,
                width,
                height,
                "External effect immutable input",
            )),
        })
    }
}

fn effect_bindings(device: &wgpu::Device, uses_histogram: bool) -> wgpu::BindGroupLayout {
    let mut entries = vec![
        wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        },
        wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: wgpu::TextureFormat::Rgba32Float,
                view_dimension: wgpu::TextureViewDimension::D2,
            },
            count: None,
        },
        wgpu::BindGroupLayoutEntry {
            binding: 2,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: std::num::NonZeroU64::new(
                    (32 + MAX_PARAMETERS * std::mem::size_of::<f32>()) as u64,
                ),
            },
            count: None,
        },
        wgpu::BindGroupLayoutEntry {
            binding: 3,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        },
    ];
    if uses_histogram {
        for (binding, read_only, min_size) in [(4, true, 4096), (5, false, 4096)] {
            entries.push(wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only },
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(min_size),
                },
                count: None,
            });
        }
    }
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("GPU effect bindings"),
        entries: &entries,
    })
}

fn is_exact_histogram_effect(plugin: &RegisteredPlugin, shader: &str) -> bool {
    let id = plugin.manifest.id.as_str();
    let admitted = match id {
        crate::effects::AUTO_LEVELS_ID => {
            include_str!("../examples/plugins/external-builtin-auto-levels/auto_levels.wgsl")
        }
        crate::effects::AUTO_CONTRAST_ID => {
            include_str!("../examples/plugins/external-builtin-auto-contrast/auto_contrast.wgsl")
        }
        crate::effects::AUTO_COLOR_ID => {
            include_str!("../examples/plugins/external-builtin-auto-color/auto_color.wgsl")
        }
        crate::effects::EQUALIZE_ID => {
            include_str!("../examples/plugins/external-builtin-equalize/equalize.wgsl")
        }
        _ => return false,
    };
    admitted == shader
        && plugin_api::shipped_gpu_effect_manifest(id)
            .is_some_and(|manifest| plugin.manifest == *manifest)
}

struct Runtime {
    gpu: crate::gpu::Gpu,
    pipelines: HashMap<std::sync::Arc<PipelineKey>, Vec<std::sync::Arc<wgpu::ComputePipeline>>>,
    pipeline_order: VecDeque<std::sync::Arc<PipelineKey>>,
    effect_bind_group_layout: wgpu::BindGroupLayout,
    histogram_effect_layout: Option<wgpu::BindGroupLayout>,
    resident_histogram: Option<crate::gpu_histogram::ResidentHistogram>,
    precision_pipeline: wgpu::ComputePipeline,
    frame: Option<FrameResources>,
    /// Route only exact shipped turbulence→Hue pairs through the internal fused pipeline.
    turbulence_hue_fusion_enabled: bool,
    #[cfg(test)]
    force_disable_zero_alpha_optimization: bool,
    fullwide_pipeline: Option<crate::fullwide_gpu_runtime::Pipeline>,
    q53_pipeline: Option<crate::q53_hybrid_runtime::HybridPipeline>,
}

impl Runtime {
    fn new() -> Result<Self> {
        let gpu = crate::gpu::Gpu::new()?;
        let _pipeline_guard = gpu.context.pipeline_lock.lock().map_err(|_| {
            error(
                "GPU_EFFECT_ERROR",
                "gpu-effects",
                "GPU pipeline lock poisoned",
            )
        })?;
        let device = &gpu.device;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let effect_bind_group_layout = effect_bindings(device, false);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Host precision boundary"),
            source: wgpu::ShaderSource::Wgsl(PRECISION_WGSL.into()),
        });
        let precision_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Host precision boundary"),
            layout: None,
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        if let Some(failure) = pollster::block_on(scope.pop()) {
            return Err(error(
                "GPU_EFFECT_ERROR",
                "gpu-effects",
                &failure.to_string(),
            ));
        }
        drop(_pipeline_guard);
        Ok(Self {
            gpu,
            pipelines: HashMap::new(),
            pipeline_order: VecDeque::new(),
            effect_bind_group_layout,
            histogram_effect_layout: None,
            resident_histogram: None,
            precision_pipeline,
            frame: None,
            turbulence_hue_fusion_enabled: true,
            #[cfg(test)]
            force_disable_zero_alpha_optimization: false,
            fullwide_pipeline: None,
            q53_pipeline: None,
        })
    }

    fn remember_pipelines(
        &mut self,
        key: PipelineKey,
        pipelines: Vec<std::sync::Arc<wgpu::ComputePipeline>>,
    ) {
        let key = std::sync::Arc::new(key);
        if self.pipeline_order.len() >= MAX_CACHED_EFFECT_PIPELINES {
            let oldest = self
                .pipeline_order
                .pop_front()
                .expect("a full cache has an oldest entry");
            self.pipelines.remove(&oldest);
        }
        self.pipeline_order.push_back(key.clone());
        self.pipelines.insert(key, pipelines);
    }

    fn pipeline_set(
        &mut self,
        plugin: &RegisteredPlugin,
        shader_text: &str,
    ) -> Result<Vec<std::sync::Arc<wgpu::ComputePipeline>>> {
        let descriptor = plugin.manifest.gpu.as_ref().ok_or_else(|| {
            error(
                "GPU_EFFECT_ERROR",
                &plugin.manifest.id,
                "GPU descriptor is missing",
            )
        })?;
        if plugin.manifest.implementation.kind != GPU_EFFECT_KIND
            || descriptor.abi != GPU_EFFECT_ABI
            || descriptor.workgroup_size != Some([8, 8, 1])
        {
            return Err(error(
                "GPU_EFFECT_ERROR",
                &plugin.manifest.id,
                "unsupported GPU effect ABI",
            ));
        }
        let uses_histogram = is_exact_histogram_effect(plugin, shader_text);
        let entries = descriptor
            .pass_entry_points()
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        if entries.is_empty() || entries.len() > 8 {
            return Err(error(
                "GPU_EFFECT_ERROR",
                &plugin.manifest.id,
                "invalid GPU pass count",
            ));
        }
        let key = PipelineKey {
            id: plugin.manifest.id.clone(),
            shader: shader_text.to_owned(),
            entry_points: entries.clone(),
        };
        if let Some(pipelines) = self.pipelines.get(&key) {
            return Ok(pipelines.clone());
        }
        let _pipeline_guard = self.gpu.context.pipeline_lock.lock().map_err(|_| {
            error(
                "GPU_EFFECT_ERROR",
                "gpu-effects",
                "GPU pipeline lock poisoned",
            )
        })?;
        // Another shared-device backend may have compiled this pipeline while
        // this runtime waited for the device's serialized error-scope stack.
        if let Some(pipelines) = self.pipelines.get(&key) {
            return Ok(pipelines.clone());
        }
        let scope = self
            .gpu
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let module = self
            .gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(&plugin.manifest.id),
                source: wgpu::ShaderSource::Wgsl(shader_text.into()),
            });
        let pipeline_layout =
            self.gpu
                .device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("External GPU effect ABI"),
                    bind_group_layouts: &[Some(if uses_histogram {
                        self.histogram_effect_layout
                            .get_or_insert_with(|| effect_bindings(&self.gpu.device, true))
                    } else {
                        &self.effect_bind_group_layout
                    })],
                    immediate_size: 0,
                });
        let pipelines = entries
            .iter()
            .map(|entry| {
                std::sync::Arc::new(self.gpu.device.create_compute_pipeline(
                    &wgpu::ComputePipelineDescriptor {
                        label: Some(entry),
                        layout: Some(&pipeline_layout),
                        module: &module,
                        entry_point: Some(entry),
                        compilation_options: Default::default(),
                        cache: None,
                    },
                ))
            })
            .collect::<Vec<_>>();
        if let Some(failure) = pollster::block_on(scope.pop()) {
            return Err(error(
                "GPU_EFFECT_SHADER_INVALID",
                &plugin.manifest.id,
                &failure.to_string(),
            ));
        }
        drop(_pipeline_guard);
        self.remember_pipelines(key, pipelines.clone());
        Ok(pipelines)
    }

    fn internal_turbulence_hue_pipeline(
        &mut self,
        zero_alpha_variant: bool,
        precision: TurbulencePrecision,
    ) -> Result<std::sync::Arc<wgpu::ComputePipeline>> {
        let q34 = precision == TurbulencePrecision::FixedQ30_34;
        let shader = match (q34, zero_alpha_variant) {
            (true, true) => TURBULENCE_HUE_Q34_FUSED_ZERO_ALPHA_SHADER,
            (true, false) => TURBULENCE_HUE_Q34_FUSED_SHADER,
            (false, true) => TURBULENCE_HUE_FUSED_ZERO_ALPHA_SHADER,
            (false, false) => TURBULENCE_HUE_FUSED_SHADER,
        };
        let key = PipelineKey {
            id: if q34 {
                format!(
                    "{TURBULENCE_HUE_FUSION_PIPELINE_ID}/fixed-q30.34-v1/zero-alpha={zero_alpha_variant}"
                )
            } else {
                format!("{TURBULENCE_HUE_FUSION_PIPELINE_ID}/zero-alpha={zero_alpha_variant}")
            },
            shader: shader.to_owned(),
            entry_points: vec!["main".to_owned()],
        };
        if let Some(pipelines) = self.pipelines.get(&key) {
            return pipelines.first().cloned().ok_or_else(|| {
                error(
                    "GPU_EFFECT_ERROR",
                    TURBULENCE_HUE_FUSION_PIPELINE_ID,
                    "cached internal pipeline is missing",
                )
            });
        }
        let _pipeline_guard = self.gpu.context.pipeline_lock.lock().map_err(|_| {
            error(
                "GPU_EFFECT_ERROR",
                "gpu-effects",
                "GPU pipeline lock poisoned",
            )
        })?;
        if let Some(pipelines) = self.pipelines.get(&key) {
            return pipelines.first().cloned().ok_or_else(|| {
                error(
                    "GPU_EFFECT_ERROR",
                    TURBULENCE_HUE_FUSION_PIPELINE_ID,
                    "cached internal pipeline is missing",
                )
            });
        }
        let scope = self
            .gpu
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let module = self
            .gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(TURBULENCE_HUE_FUSION_PIPELINE_ID),
                source: wgpu::ShaderSource::Wgsl(shader.into()),
            });
        let layout = self
            .gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(TURBULENCE_HUE_FUSION_PIPELINE_ID),
                bind_group_layouts: &[Some(&self.effect_bind_group_layout)],
                immediate_size: 0,
            });
        let pipeline = std::sync::Arc::new(self.gpu.device.create_compute_pipeline(
            &wgpu::ComputePipelineDescriptor {
                label: Some(TURBULENCE_HUE_FUSION_PIPELINE_ID),
                layout: Some(&layout),
                module: &module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            },
        ));
        if let Some(failure) = pollster::block_on(scope.pop()) {
            return Err(error(
                "GPU_EFFECT_SHADER_INVALID",
                TURBULENCE_HUE_FUSION_PIPELINE_ID,
                &failure.to_string(),
            ));
        }
        drop(_pipeline_guard);
        self.remember_pipelines(key, vec![pipeline.clone()]);
        Ok(pipeline)
    }

    fn internal_turbulence_hue_terminal_pipeline(
        &mut self,
        zero_alpha_variant: bool,
        precision: TurbulencePrecision,
    ) -> Result<std::sync::Arc<wgpu::ComputePipeline>> {
        let shader = match (precision, zero_alpha_variant) {
            (TurbulencePrecision::FixedQ30_34, true) => TURBULENCE_HUE_TERMINAL_Q34_ZERO_SHADER,
            (TurbulencePrecision::FixedQ30_34, false) => TURBULENCE_HUE_TERMINAL_Q34_SHADER,
            (TurbulencePrecision::LegacyF32, true) => TURBULENCE_HUE_TERMINAL_LEGACY_ZERO_SHADER,
            (TurbulencePrecision::LegacyF32, false) => TURBULENCE_HUE_TERMINAL_LEGACY_SHADER,
        };
        let key = PipelineKey {
            id: format!(
                "{TURBULENCE_HUE_TERMINAL_PIPELINE_ID}/{precision:?}/zero-alpha={zero_alpha_variant}"
            ),
            shader: shader.to_owned(),
            entry_points: vec!["main".to_owned()],
        };
        if let Some(pipelines) = self.pipelines.get(&key) {
            return pipelines.first().cloned().ok_or_else(|| {
                error(
                    "GPU_EFFECT_ERROR",
                    TURBULENCE_HUE_TERMINAL_PIPELINE_ID,
                    "cached terminal pipeline is missing",
                )
            });
        }
        let _pipeline_guard = self.gpu.context.pipeline_lock.lock().map_err(|_| {
            error(
                "GPU_EFFECT_ERROR",
                "gpu-effects",
                "GPU pipeline lock poisoned",
            )
        })?;
        if let Some(pipelines) = self.pipelines.get(&key) {
            return pipelines.first().cloned().ok_or_else(|| {
                error(
                    "GPU_EFFECT_ERROR",
                    TURBULENCE_HUE_TERMINAL_PIPELINE_ID,
                    "cached terminal pipeline is missing",
                )
            });
        }
        let scope = self
            .gpu
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let module = self
            .gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(TURBULENCE_HUE_TERMINAL_PIPELINE_ID),
                source: wgpu::ShaderSource::Wgsl(shader.into()),
            });
        // Auto layout is intentionally separate from the three/four-binding
        // ordinary effect ABI and includes the backdrop at binding 4.
        let pipeline = std::sync::Arc::new(self.gpu.device.create_compute_pipeline(
            &wgpu::ComputePipelineDescriptor {
                label: Some(TURBULENCE_HUE_TERMINAL_PIPELINE_ID),
                layout: None,
                module: &module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            },
        ));
        if let Some(failure) = pollster::block_on(scope.pop()) {
            return Err(error(
                "GPU_EFFECT_SHADER_INVALID",
                TURBULENCE_HUE_TERMINAL_PIPELINE_ID,
                &failure.to_string(),
            ));
        }
        drop(_pipeline_guard);
        self.remember_pipelines(key, vec![pipeline.clone()]);
        Ok(pipeline)
    }

    fn internal_wave_terminal_pipeline(&mut self) -> Result<std::sync::Arc<wgpu::ComputePipeline>> {
        let key = PipelineKey {
            id: WAVE_TERMINAL_PIPELINE_ID.to_owned(),
            shader: WAVE_TERMINAL_SHADER.to_owned(),
            entry_points: vec!["main".to_owned()],
        };
        if let Some(pipelines) = self.pipelines.get(&key) {
            return pipelines.first().cloned().ok_or_else(|| {
                error(
                    "GPU_EFFECT_ERROR",
                    WAVE_TERMINAL_PIPELINE_ID,
                    "cached terminal pipeline is missing",
                )
            });
        }
        let _pipeline_guard = self.gpu.context.pipeline_lock.lock().map_err(|_| {
            error(
                "GPU_EFFECT_ERROR",
                "gpu-effects",
                "GPU pipeline lock poisoned",
            )
        })?;
        if let Some(pipelines) = self.pipelines.get(&key) {
            return pipelines.first().cloned().ok_or_else(|| {
                error(
                    "GPU_EFFECT_ERROR",
                    WAVE_TERMINAL_PIPELINE_ID,
                    "cached terminal pipeline is missing",
                )
            });
        }
        let scope = self
            .gpu
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        let module = self
            .gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(WAVE_TERMINAL_PIPELINE_ID),
                source: wgpu::ShaderSource::Wgsl(WAVE_TERMINAL_SHADER.into()),
            });
        let pipeline = std::sync::Arc::new(self.gpu.device.create_compute_pipeline(
            &wgpu::ComputePipelineDescriptor {
                label: Some(WAVE_TERMINAL_PIPELINE_ID),
                layout: None,
                module: &module,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                cache: None,
            },
        ));
        if let Some(failure) = pollster::block_on(scope.pop()) {
            return Err(error(
                "GPU_EFFECT_SHADER_INVALID",
                WAVE_TERMINAL_PIPELINE_ID,
                &failure.to_string(),
            ));
        }
        drop(_pipeline_guard);
        self.remember_pipelines(key, vec![pipeline.clone()]);
        Ok(pipeline)
    }

    fn planned_effect_stages(
        plugin: &RegisteredPlugin,
        shader_text: &str,
        values: &[f32; MAX_PARAMETERS],
        stage_count: usize,
    ) -> Vec<usize> {
        let mut stages: Vec<usize> = (0..stage_count).collect();
        let id = plugin.manifest.id.as_str();
        if id == crate::effects::FAST_BOX_BLUR_ID
            && stage_count == 8
            && shader_text
                == include_str!(
                    "../examples/plugins/external-builtin-fast-box-blur/fast_box_blur.wgsl"
                )
            && plugin_api::shipped_gpu_effect_manifest(id)
                .is_some_and(|manifest| plugin.manifest == *manifest)
        {
            if values[0] == 0.0 {
                return vec![0];
            }
            let iterations = values[1] as usize;
            let dimensions = values[2] as usize;
            stages.retain(|stage| {
                stage / 2 < iterations && (dimensions == 0 || stage % 2 + 1 == dimensions)
            });
            return stages;
        }
        if id == crate::effects::MATTE_CHOKER_ID
            && stage_count == 8
            && shader_text
                == include_str!(
                    "../examples/plugins/external-builtin-matte-choker/matte_choker.wgsl"
                )
            && plugin_api::shipped_gpu_effect_manifest(id)
                .is_some_and(|manifest| plugin.manifest == *manifest)
        {
            let iterations = values[6] as usize;
            // Inactive passes copy their input. The final pass must still run
            // because it restores the original straight RGB at covered pixels.
            stages.retain(|stage| *stage == 7 || stage / 4 < iterations);
            return stages;
        }
        if id == crate::effects::COLOR_KEY_ID
            && stage_count == 5
            && shader_text
                == include_str!("../examples/plugins/external-builtin-color-key/color_key.wgsl")
            && plugin_api::shipped_gpu_effect_manifest(id)
                .is_some_and(|manifest| plugin.manifest == *manifest)
        {
            if values[4] == 0.0 {
                stages.retain(|stage| !matches!(stage, 1 | 2));
            }
            if values[5] < 0.1 {
                stages.retain(|stage| *stage != 3);
            }
            return stages;
        }
        if let Some(shipped) = match id {
            crate::effects::REFINE_SOFT_MATTE_ID => Some(include_str!(
                "../examples/plugins/external-builtin-refine-soft-matte/refine_soft_matte.wgsl"
            )),
            crate::effects::REFINE_HARD_MATTE_ID => Some(include_str!(
                "../examples/plugins/external-builtin-refine-hard-matte/refine_hard_matte.wgsl"
            )),
            _ => None,
        } {
            let sigma = values[0] * 0.005 * (values[1] * values[1] + values[2] * values[2]).sqrt();
            if stage_count == 2
                && sigma < 0.049
                && shader_text == shipped
                && plugin_api::shipped_gpu_effect_manifest(id)
                    .is_some_and(|manifest| plugin.manifest == *manifest)
            {
                return vec![1];
            }
        }
        if id == crate::effects::CURL_NOISE_ID
            && stage_count == 2
            && shader_text
                == include_str!("../examples/plugins/external-builtin-curl-noise/curl_noise.wgsl")
            && plugin_api::shipped_gpu_effect_manifest(id)
                .is_some_and(|manifest| plugin.manifest == *manifest)
            && (values[0] >= 0.5 || values[1] == 0.0)
        {
            return vec![0];
        }
        if id == crate::effects::LUMINANCE_IMAGE_WIPE_ID
            && stage_count == 2
            && shader_text == include_str!("../examples/plugins/external-builtin-luminance-image-wipe/luminance_image_wipe.wgsl")
            && plugin_api::shipped_gpu_effect_manifest(id).is_some_and(|manifest| plugin.manifest == *manifest)
            && (values[0] <= 0.0 || values[0] >= 100.0 || values[4] < 0.1)
        {
            return vec![1];
        }
        if id == crate::effects::GAUSSIAN_BLUR_LEGACY_ID
            && stage_count == 2
            && shader_text == include_str!("../examples/plugins/external-builtin-gaussian-blur-legacy/gaussian_blur_legacy.wgsl")
            && plugin_api::shipped_gpu_effect_manifest(id).is_some_and(|manifest| plugin.manifest == *manifest)
        {
            if values[0] <= 0.1 || values[1] == 1.0 { return vec![0]; }
            if values[1] == 2.0 { return vec![1]; }
        }
        if id == crate::effects::DETAIL_UPSCALE_ID
            && stage_count == 3
            && shader_text == include_str!("../examples/plugins/external-builtin-detail-preserving-upscale/detail_preserving_upscale.wgsl")
            && plugin_api::shipped_gpu_effect_manifest(id).is_some_and(|manifest| plugin.manifest == *manifest)
            && (values[0] == 100.0 || values[1] == 0.0)
        {
            return vec![2];
        }
        if id == crate::effects::SCREEN_KEY_ID
            && stage_count == 4
            && shader_text
                == include_str!("../examples/plugins/external-builtin-screen-key/screen_key.wgsl")
            && plugin_api::shipped_gpu_effect_manifest(id)
                .is_some_and(|manifest| plugin.manifest == *manifest)
        {
            if values[0] == 3.0 {
                return vec![3];
            }
            if values[10] == 0.0 && values[11] == 0.0 {
                return vec![0, 3];
            }
        }
        let skip_first_pass = match id {
            crate::effects::FILL_ID => {
                let exact_shader =
                    include_str!("../examples/plugins/external-builtin-fill/fill.wgsl");
                shader_text == exact_shader
                    && plugin
                        .manifest
                        .parameters
                        .iter()
                        .position(|p| p.id == "horizontal_feather")
                        .is_some_and(|index| values[index] < 0.5)
            }
            crate::effects::SHARPEN_ID => {
                let exact_shader =
                    include_str!("../examples/plugins/external-builtin-sharpen/sharpen.wgsl");
                shader_text == exact_shader && values[0] == 0.0
            }
            _ => false,
        };
        if skip_first_pass
            && stage_count == 2
            && plugin_api::shipped_gpu_effect_manifest(id)
                .is_some_and(|manifest| plugin.manifest == *manifest)
        {
            // These shipped terminal passes can read the immutable input
            // directly when the first convolution would be redundant.
            return vec![1];
        }
        let (expected_manifest, expected_shader) = match plugin.manifest.id.as_str() {
            "com.aetherflow.builtin.chroma-key" => (CHROMA_KEY_MANIFEST, CHROMA_KEY_SHADER),
            "com.aetherflow.builtin.luma-key" => (LUMA_KEY_MANIFEST, LUMA_KEY_SHADER),
            _ => return stages,
        };
        // Compare the already-loaded typed manifest to the embedded shipped
        // manifest. This protects parameter order/schema used by the uniform
        // ABI even if the package file changes after registry loading.
        let expected_manifest =
            serde_json::from_slice::<plugin_api::EffectPluginManifest>(expected_manifest);
        if shader_text != expected_shader
            || !expected_manifest.is_ok_and(|manifest| plugin.manifest == manifest)
            || stage_count != 7
        {
            return stages;
        }
        let Some(gpu_descriptor) = plugin.manifest.gpu.as_ref() else {
            return stages;
        };
        let expected_shader_path = if plugin.manifest.id == "com.aetherflow.builtin.chroma-key" {
            "chroma_key.wgsl"
        } else {
            "luma_key.wgsl"
        };
        let entries = gpu_descriptor.pass_entry_points();
        if gpu_descriptor.abi != GPU_EFFECT_ABI
            || gpu_descriptor.shader_path != expected_shader_path
            || entries.len() != 7
            || entries.iter().any(|entry| *entry != "main")
        {
            return stages;
        }
        let parameter_index = |name: &str| {
            plugin
                .manifest
                .parameters
                .iter()
                .position(|parameter| parameter.id == name)
        };
        let (Some(grow_index), Some(feather_index)) =
            (parameter_index("grow"), parameter_index("feather"))
        else {
            return stages;
        };
        // Match the shipped WGSL expression on the packed f32 uniform words:
        // i32(floor(p + 0.5)), then clamp feather at zero.
        let grow = values[grow_index];
        let feather = values[feather_index];
        if !(-16.0..=16.0).contains(&grow) || !(0.0..=16.0).contains(&feather) {
            return stages;
        }
        let rounded_grow = (grow + 0.5).floor() as i32;
        let rounded_feather = ((feather + 0.5).floor() as i32).max(0);
        if rounded_grow == 0 {
            stages.retain(|stage| !matches!(*stage, 2 | 3));
        }
        if rounded_feather == 0 {
            stages.retain(|stage| !matches!(*stage, 4 | 5));
        }
        stages
    }

    fn process_frame(
        &mut self,
        image: &GpuFrame,
        effects: &[Effect],
        hdr: bool,
        depth: u32,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(GpuFrame, GpuEffectReport)> {
        self.process_frame_with_turbulence_domain(image, effects, hdr, depth, None, cancelled)
    }

    fn process_frame_with_turbulence_domain(
        &mut self,
        image: &GpuFrame,
        effects: &[Effect],
        hdr: bool,
        depth: u32,
        turbulence_domain: Option<&TurbulenceDomain>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(GpuFrame, GpuEffectReport)> {
        let chain = self.resolve_effect_chain_with_turbulence_domain(
            image,
            effects,
            hdr,
            depth,
            turbulence_domain,
            cancelled,
            false,
        )?;
        let started = chain.started;
        self.dispatch_validated_chain(image, chain, cancelled, started)
    }

    /// Validate every effect and resolve the exact pipelines/stage plan before
    /// returning an opaque token. A caller may build a job-local CSE key from
    /// this token before dispatch. `build_cache_key` keeps normal calls free of
    /// key serialization work until a render job opts into CSE.
    #[cfg(test)]
    pub(crate) fn resolve_effect_chain(
        &mut self,
        image: &GpuFrame,
        effects: &[Effect],
        hdr: bool,
        depth: u32,
        cancelled: &dyn Fn() -> bool,
        build_cache_key: bool,
    ) -> Result<ValidatedEffectChain> {
        self.resolve_effect_chain_with_turbulence_domain(
            image,
            effects,
            hdr,
            depth,
            None,
            cancelled,
            build_cache_key,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "This overload preserves the existing resolver inputs and adds the optional validated layer domain."
    )]
    pub(crate) fn resolve_effect_chain_with_turbulence_domain(
        &mut self,
        image: &GpuFrame,
        effects: &[Effect],
        hdr: bool,
        depth: u32,
        turbulence_domain: Option<&TurbulenceDomain>,
        cancelled: &dyn Fn() -> bool,
        build_cache_key: bool,
    ) -> Result<ValidatedEffectChain> {
        let started = Instant::now();
        let turbulence_domain = turbulence_domain
            .copied()
            .map(TurbulenceDomain::validated)
            .transpose()?;
        let width = image.width();
        let height = image.height();
        if !matches!(depth, 8 | 16 | 32) {
            return Err(error(
                "INVALID_VALUE",
                "gpu-effects.depth",
                "working precision must be 8, 16, or 32 bpc",
            ));
        }
        if effects.is_empty() || effects.len() > MAX_NATIVE_EFFECT_BATCH {
            return Err(error(
                "INVALID_VALUE",
                "gpu-effects",
                "invalid image or effect batch",
            ));
        }
        if !image.role().is_color() {
            return Err(error(
                "INVALID_IMAGE_ROLE",
                "gpu-effects",
                "GPU color effects require a premultiplied color image",
            ));
        }
        if !std::sync::Arc::ptr_eq(&image.context(), &self.gpu.context)
            || image.depth() as u32 != depth
            || image.hdr() != hdr
        {
            return Err(error(
                "GPU_CONTEXT_MISMATCH",
                "gpu-effects",
                "frame context or precision metadata does not match this effect pass",
            ));
        }
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-effects",
                "render superseded before GPU dispatch",
            ));
        }
        let mut validated = Vec::with_capacity(effects.len());
        for effect in effects {
            if !effect.enabled {
                return Err(error(
                    "INVALID_VALUE",
                    &effect.kind,
                    "disabled effect in GPU batch",
                ));
            }
            let package_id = package_id_for_effect(&effect.kind).ok_or_else(|| {
                error(
                    "GPU_EFFECT_UNAVAILABLE",
                    &effect.kind,
                    "effect has no registered GPU implementation",
                )
            })?;
            let (plugin, enabled) =
                plugin_api::external_effect_plugin(package_id).ok_or_else(|| {
                    error(
                        "GPU_EFFECT_UNAVAILABLE",
                        &effect.kind,
                        "GPU effect package is not installed",
                    )
                })?;
            if !enabled || plugin.manifest.implementation.kind != GPU_EFFECT_KIND {
                return Err(error(
                    "GPU_EFFECT_UNAVAILABLE",
                    &effect.kind,
                    "GPU effect package is not enabled",
                ));
            }
            if plugin.manifest.parameters.len() > MAX_PARAMETERS {
                return Err(error(
                    "GPU_EFFECT_LIMIT",
                    &effect.kind,
                    "GPU effects support at most 256 parameters",
                ));
            }
            let mut sampled = crate::effects::animated(effect, image.time());
            // Legacy serialized IDs can opt into an explicitly enabled GPU
            // replacement without rewriting the project. Resolve old field
            // names first, then read parameters using the canonical schema.
            if sampled.params.values().any(|value| !value.is_finite()) {
                return Err(error(
                    "INVALID_VALUE",
                    &effect.kind,
                    "GPU effect parameter is nonfinite",
                ));
            }
            let turbulence_controls = if effect.kind == "turbulence_noise" {
                Some(crate::effects::turbulence_noise_controls(&sampled))
            } else {
                None
            };
            sampled.kind = package_id.to_owned();
            if package_id == plugin_api::BUILTIN_CURVES_ID
                && !crate::effects::valid_curve_slots(&sampled)
            {
                return Err(error(
                    "INVALID_VALUE",
                    &effect.kind,
                    "editable curve point counts or input coordinates are invalid",
                ));
            }
            let mut provided = sampled.params.clone();
            if plugin
                .manifest
                .parameters
                .iter()
                .any(|schema| schema.id == "amount")
            {
                provided.insert("amount".into(), sampled.amount);
            }
            if provided.values().any(|value| !value.is_finite()) {
                return Err(error(
                    "INVALID_VALUE",
                    &effect.kind,
                    "GPU effect parameter is nonfinite",
                ));
            }
            // Preserve the legacy turbulence normalization before applying
            // the plugin schema: old projects round/clamp these three values
            // before dispatch. Keep every original key in `provided` so the
            // shared validator still rejects unknown controls, but replace
            // these known controls with the exact canonical values used by
            // the shader.
            if let Some((octaves, lacunarity, persistence)) = turbulence_controls {
                provided.insert("octaves".into(), octaves);
                provided.insert("lacunarity".into(), lacunarity);
                provided.insert("persistence".into(), persistence);
            }
            // Certified stock render-target markers are transient and must not
            // be mistaken for authored values or accepted on another package.
            // Preserve the original Voronoi path; distort has a separate
            // marker family and exact shipped manifest/shader requirement.
            let voronoi_keys = crate::node_graph::VORONOI_PREVIEW_SCALES;
            let distort_keys = crate::node_graph::DISTORT_PREVIEW_SCALES;
            let has_voronoi_scale = voronoi_keys.iter().any(|key| provided.contains_key(*key));
            let has_distort_scale = distort_keys.iter().any(|key| provided.contains_key(*key));
            if has_voronoi_scale && has_distort_scale {
                return Err(error("INVALID_VALUE", &effect.kind, "Mixed preview scale controls"));
            }
            let preview_scales = if has_voronoi_scale || has_distort_scale {
                let keys = if has_voronoi_scale {
                    if package_id != "com.aetherflow.builtin.voronoi-noise" {
                        return Err(error("INVALID_VALUE", &effect.kind, "Voronoi preview controls only apply to Voronoi"));
                    }
                    voronoi_keys
                } else {
                    if !crate::node_graph::is_stock_distort_preview_package(package_id)
                        || plugin_api::shipped_gpu_effect_manifest(package_id) != Some(&plugin.manifest)
                    {
                        return Err(error("INVALID_VALUE", &effect.kind, "Distort preview controls require the certified shipped distortion package"));
                    }
                    distort_keys
                };
                let values = keys.map(|key|provided.remove(key));
                let [Some(s), Some(x), Some(y)] = values else {
                    return Err(error("INVALID_VALUE", &effect.kind, "Incomplete effect preview scale"));
                };
                if ![s,x,y].iter().all(|v|v.is_finite() && *v > 0. && *v <= 1.)
                    || (s-(x*y).sqrt()).abs()>1e-12 {
                    return Err(error("INVALID_VALUE", &effect.kind, "Invalid effect preview scale"));
                }
                Some([s,x,y])
            } else {None};
            let mut resolved = plugin_api::validate_worker_parameters(&plugin, &provided)
                .map_err(|failure| error("INVALID_VALUE", &effect.kind, &failure.to_string()))?;
            if let Some([s,x,y]) = preview_scales {
                for schema in &plugin.manifest.parameters {
                    if matches!(schema.units.as_str(),"pixel"|"pixels"|"pixel/s"|"pixels/s") {
                        let axis = if schema.id.ends_with("_x"){x}else if schema.id.ends_with("_y"){y}else{s};
                        *resolved.get_mut(&schema.id).expect("validated parameter") *= axis;
                    }
                }
            }
            for schema in &plugin.manifest.parameters {
                let value = resolved[&schema.id];
                if !value.is_finite() || value.abs() > f32::MAX as f64 {
                    return Err(error(
                        "INVALID_VALUE",
                        &schema.id,
                        "GPU effect parameter is nonfinite or outside f32",
                    ));
                }
                if crate::effects::parameter_requires_hold(package_id, &schema.id)
                    && value.fract() != 0.0
                {
                    return Err(error(
                        "INVALID_VALUE",
                        &schema.id,
                        "GPU effect parameter must be discrete",
                    ));
                }
            }
            validated.push((effect, plugin, resolved));
        }
        // Finish schema validation for the entire chain before loading shader
        // sources or allocating pipelines. A bad later effect has no GPU setup
        // side effects for earlier valid entries.
        let mut prepared = Vec::with_capacity(validated.len());
        let mut cache_effects = build_cache_key.then(|| Vec::with_capacity(validated.len()));
        for (effect, plugin, resolved) in validated {
            let id = effect.kind.clone();
            let shader = plugin_api::load_gpu_effect_shader(&plugin)
                .map_err(|e| error("GPU_EFFECT_PACKAGE", &id, &e.to_string()))?;
            if crate::node_graph::DISTORT_PREVIEW_SCALES.iter().any(|key|effect.params.contains_key(*key))
                && !plugin_api::matches_shipped_gpu_effect(&plugin,&shader)
            {
                return Err(error("INVALID_VALUE", &id, "Distort preview scaling requires the exact shipped GPU shader"));
            }
            let uses_histogram = is_exact_histogram_effect(&plugin, &shader);
            if uses_histogram && self.resident_histogram.is_none() {
                self.resident_histogram = Some(crate::gpu_histogram::ResidentHistogram::new(
                    self.gpu.context.clone(),
                )?);
            }
            let time_f64 = image.time().num as f64 / image.time().den as f64;
            let exact_turbulence = is_exact_turbulence_cache_package(&plugin, &shader);
            let mapped_domain = exact_turbulence.then_some(turbulence_domain).flatten();
            let time_seconds = time_f64 as f32;
            // This temporary f32 array is used only for the existing cache
            // admission/layout predicate. Fullwide controls below still come
            // directly from the validated f64 map before GPU uniform packing.
            let mut cache_probe_values = [0.0f32; MAX_PARAMETERS];
            for (slot, schema) in plugin.manifest.parameters.iter().enumerate() {
                cache_probe_values[slot] = resolved[&schema.id] as f32;
            }
            let force_fullwide = force_fullwide_turbulence_for_test();
            let force_cache = !force_fullwide && force_turbulence_cache_for_test();
            let legacy_direct_plugin = if exact_turbulence {
                legacy_turbulence_direct_plugin(&plugin)
            } else {
                None
            };
            let resolved_octaves = resolved.get("octaves").copied();
            let low_octave_q34_scope = depth == 32
                && exact_turbulence
                && resolved_octaves
                    .is_some_and(|value| (1.0..=4.0).contains(&value) && value.fract() == 0.0);
            let low_octave_q34_words = if low_octave_q34_scope
                && legacy_direct_plugin.is_some()
                && !force_fullwide
                && !force_cache
            {
                turbulence_q30_34_words_with_domain(
                    width,
                    height,
                    time_f64,
                    &resolved,
                    mapped_domain.as_ref(),
                )
            } else {
                None
            };
            // Production never selects the known-inaccurate f32 cache for the
            // canonical 32-bpc integer 1..4-octave cohort: admitted Q34 runs
            // directly, and a Q34 refusal goes to Fullwide. The cache remains
            // a test-only forced diagnostic for that cohort and a production
            // route only outside it when its existing predicate admits.
            let turbulence_cache_layout = if exact_turbulence
                && mapped_domain.is_none()
                && !force_fullwide
                && (force_cache || (!low_octave_q34_scope && low_octave_q34_words.is_none()))
                && use_exact_turbulence_cache_route(width, height, depth, &cache_probe_values)
            {
                enable_exact_turbulence_cache(width, height, time_seconds, &mut cache_probe_values)
            } else {
                None
            };
            if exact_turbulence
                && turbulence_cache_layout.is_none()
                && legacy_direct_plugin.is_none()
            {
                return Err(error(
                    "GPU_EFFECT_UNAVAILABLE",
                    "gpu-effects.turbulence_noise",
                    "exact shipped Turbulence package failed its direct-route identity check",
                ));
            }
            let fixed_q34_words = low_octave_q34_words.or_else(|| {
                if depth == 32
                    && turbulence_cache_layout.is_none()
                    && legacy_direct_plugin.is_some()
                    && !force_fullwide
                {
                    turbulence_q30_34_words_with_domain(
                        width,
                        height,
                        time_f64,
                        &resolved,
                        mapped_domain.as_ref(),
                    )
                } else {
                    None
                }
            });
            let wide_params = if exact_turbulence
                && turbulence_cache_layout.is_none()
                && fixed_q34_words.is_none()
            {
                let get = |name: &str| {
                    resolved.get(name).copied().ok_or_else(|| {
                        error(
                            "GPU_EFFECT_PACKAGE",
                            "gpu-effects.turbulence_noise.fullwide",
                            &format!("exact package is missing {name}"),
                        )
                    })
                };
                let controls = crate::fullwide_turbulence::ResolvedControls {
                    amount: get("amount")? as f32,
                    scale: get("scale")?,
                    speed: get("speed")?,
                    seed_parameter: get("seed")?,
                    octaves: get("octaves")?,
                    lacunarity: get("lacunarity")?,
                    persistence: get("persistence")?,
                    offset_x: get("offset_x")?,
                    offset_y: get("offset_y")?,
                    rotation_degrees: get("rotation")?,
                    pattern_phase: get("phase")?,
                };
                Some(
                    crate::fullwide_turbulence::prepare_params_with_domain(
                        width,
                        height,
                        time_f64,
                        controls,
                        mapped_domain.map(|domain| (domain.local_from_target, domain.local_extent)),
                    )
                    .map_err(|problem| {
                        error(
                            "GPU_EFFECT_UNAVAILABLE",
                            "gpu-effects.turbulence_noise.fullwide",
                            &format!("fullwide preflight refused: {problem:?}"),
                        )
                    })?,
                )
            } else {
                None
            };
            // Q53 is a bounded identity/default-fractal optimization for the
            // 8/16-bpc Fullwide route. The optional horizontal cache is chosen
            // only after exact layout and shared-pool reservation preflight.
            let mut q53_prepared = None;
            if matches!(depth, 8 | 16)
                && exact_turbulence
                && mapped_domain.is_none()
                && legacy_direct_plugin.is_some()
                && !force_fullwide
                && !force_cache
            {
                if let Some(params) = wide_params {
                    if let Some(uniform) = crate::q53_hybrid_runtime::prepare_q53_uniform(params) {
                        let (transient_used, transient_limit, _) =
                            self.gpu.context.transient_usage()?;
                        let candidate_layout = transient_limit
                            .checked_sub(transient_used)
                            .and_then(|available| {
                                crate::q53_horizontal_cache::prepare_layout_with_budget(
                                    params,
                                    uniform.bytes(),
                                    &self.gpu.device.limits(),
                                    available,
                                )
                            });
                        let mut horizontal_layout = None;
                        let mut reservation = None;
                        if let Some(layout) = candidate_layout {
                            match self.gpu.context.reserve_transient(
                                layout.reservation_bytes,
                                "Q53 exact horizontal-cache scratch",
                            ) {
                                Ok(held) => {
                                    horizontal_layout = Some(layout);
                                    reservation = Some(held);
                                }
                                Err(problem)
                                    if problem.code == "GPU_RESOURCE_BUDGET"
                                        && self.gpu.context.transient_usage().is_ok() =>
                                {
                                    // Select direct Q53 before any command is submitted.
                                }
                                Err(problem) => return Err(problem),
                            }
                        }
                        if reservation.is_none() {
                            if let Some(bytes) =
                                crate::q53_hybrid_runtime::q53_transient_reservation_bytes(
                                    params,
                                    &self.gpu.device.limits(),
                                )
                            {
                                match self
                                    .gpu
                                    .context
                                    .reserve_transient(bytes, "Q53 certified Turbulence scratch")
                                {
                                    Ok(held) => reservation = Some(held),
                                    Err(problem)
                                        if problem.code == "GPU_RESOURCE_BUDGET"
                                            && self.gpu.context.transient_usage().is_ok() =>
                                    {
                                        // Direct Q53 is also refused before submit; Fullwide remains.
                                    }
                                    Err(problem) => return Err(problem),
                                }
                            }
                        }
                        if let Some(reservation) = reservation {
                            if self.q53_pipeline.is_none() {
                                self.q53_pipeline = Some(
                                    crate::q53_hybrid_runtime::HybridPipeline::new(
                                        self.gpu.context.clone(),
                                    )
                                    .map_err(|problem| {
                                        error(
                                            "GPU_EFFECT_SHADER_INVALID",
                                            "gpu-effects.turbulence_noise.q53",
                                            &problem,
                                        )
                                    })?,
                                );
                            }
                            if horizontal_layout.is_some() {
                                self.q53_pipeline
                                    .as_mut()
                                    .expect("Q53 pipeline was created above")
                                    .prepare_horizontal_cache()
                                    .map_err(|problem| {
                                        error(
                                            "GPU_EFFECT_SHADER_INVALID",
                                            "gpu-effects.turbulence_noise.q53_horizontal_cache",
                                            &problem,
                                        )
                                    })?;
                            }
                            q53_prepared = Some(PreparedQ53Turbulence {
                                params,
                                uniform,
                                horizontal_layout,
                                reservation: Some(reservation),
                            });
                        }
                    }
                }
            }
            // Cache words are already installed if this exact route is selected.
            // Pack ordinary GPU uniforms only after Fullwide f64 preflight.
            let mut values = cache_probe_values;
            if id == crate::effects::WRITE_ON_ID
                && plugin_api::matches_shipped_gpu_effect(&plugin, &shader)
            {
                pack_write_on_path(effect, image.time(), &resolved, &mut values)?;
            }
            if crate::effects::uses_layer_space(&plugin.manifest.id)
                && plugin_api::matches_shipped_gpu_effect(&plugin, &shader)
            {
                // Native Fractal Noise reserves host transform slots 32–39.
                // Mode 13 transports its original eight controls at 40–47;
                // Marble mode 14 owns its own six controls there. For modes
                // 0–12 clear the new manifest defaults, preserving old packet.
                if plugin.manifest.id == crate::effects::FRACTAL_NOISE_ID {
                    let count=plugin.manifest.parameters.len();
                    if (count==40||count==46||count==57)&&values[0]==13.0 {
                        values.copy_within(32..40,40);
                        if count==57{values[48..57].fill(0.0);}
                    }else if count==46 {
                        if values[0]==14.0{values[46..48].fill(0.0);}
                        else{values[40..48].fill(0.0);}
                    }else if count==57 {
                        if values[0]==15.0{
                            // New authored slots 46–56 reuse the family packet
                            // after the longstanding host geometry words 32–39.
                            values.copy_within(46..57,40);
                            values[51..57].fill(0.0);
                        }else if values[0]==14.0{values[46..57].fill(0.0);}
                        else{values[40..57].fill(0.0);}
                    }
                }
                // Grid 1.2 appends its cell range endpoints at manifest
                // indices 32–33. Preserve the exact existing domain locations
                // and move just those values to the Grid 1.2 kernel's 40–41.
                if plugin.manifest.id == crate::effects::GRID_ID
                    && plugin.manifest.parameters.len() == 34
                {
                    values.copy_within(32..34,40);
                }
                // These shipped kernels reserve slots 32–39 for host geometry.
                // An Image value has an identity transform and full-frame bounds.
                let domain = turbulence_domain.unwrap_or(TurbulenceDomain {
                    local_from_target: [1., 0., 0., 1., 0., 0.],
                    local_extent: [f64::from(width), f64::from(height)],
                });
                let geometry = domain
                    .local_from_target
                    .into_iter()
                    .chain(domain.local_extent);
                for (slot, component) in values[32..40].iter_mut().zip(geometry) {
                    *slot = component as f32;
                }
            }
            let zero_alpha_direct = legacy_direct_plugin.as_ref().filter(|_| {
                let q34_mapped = mapped_domain.is_some() && fixed_q34_words.is_some();
                let legacy_unmapped = mapped_domain.is_none()
                    && turbulence_zero_alpha_envelope_safe(width, height, time_seconds, &values);
                let test_forced_off = {
                    #[cfg(test)]
                    {
                        self.force_disable_zero_alpha_optimization
                    }
                    #[cfg(not(test))]
                    {
                        false
                    }
                };
                !test_forced_off
                    && (q34_mapped || legacy_unmapped)
                    && turbulence_cache_layout.is_none()
                    && wide_params.is_none()
            });
            let fusion_precision = if fixed_q34_words.is_some() {
                TurbulencePrecision::FixedQ30_34
            } else {
                TurbulencePrecision::LegacyF32
            };
            let q34_direct_plugin = fixed_q34_words
                .as_ref()
                .and(legacy_direct_plugin.as_ref())
                .map(|legacy| {
                    let mut internal = legacy.clone();
                    internal.manifest.id.push_str("/internal-fixed-q30.34-v1");
                    internal
                });
            if let Some(words) = &fixed_q34_words {
                install_turbulence_q30_34(&mut values, words);
            }
            let (
                route,
                pipelines,
                stage_plan,
                parameter_count,
                prepare_extent,
                pipeline_plugin,
                pipeline_shader,
            ) = if let Some(q53) = q53_prepared {
                // Q53's words/identity ABI are not a shipped package CSE key.
                cache_effects = None;
                (
                    PreparedRoute::Q53Hybrid(Box::new(q53)),
                    Vec::new(),
                    Vec::new(),
                    0,
                    None,
                    None,
                    "",
                )
            } else if let Some(params) = wide_params {
                if self.fullwide_pipeline.is_none() {
                    self.fullwide_pipeline = Some(
                        crate::fullwide_gpu_runtime::Pipeline::new(self.gpu.context.clone())
                            .map_err(|problem| {
                                error(
                                    "GPU_EFFECT_SHADER_INVALID",
                                    "gpu-effects.turbulence_noise.fullwide",
                                    &problem,
                                )
                            })?,
                    );
                }
                // The complete ordered chain opts out of CSE: there is no
                // exact raw-word cache-key ABI for the 320-byte route yet.
                cache_effects = None;
                (
                    PreparedRoute::FullwideTurbulence(params),
                    Vec::new(),
                    Vec::new(),
                    0,
                    None,
                    None,
                    "",
                )
            } else {
                let (pipeline_plugin, pipeline_shader) = if turbulence_cache_layout.is_some() {
                    (&plugin, shader.as_str())
                } else if let Some(q34) = &q34_direct_plugin {
                    (
                        q34,
                        if zero_alpha_direct.is_some() {
                            TURBULENCE_Q34_ZERO_ALPHA_SHADER
                        } else {
                            TURBULENCE_Q34_SHADER
                        },
                    )
                } else if let Some(legacy) = &legacy_direct_plugin {
                    (
                        legacy,
                        if zero_alpha_direct.is_some() {
                            TURBULENCE_LEGACY_ZERO_ALPHA_SHADER
                        } else {
                            TURBULENCE_LEGACY_SHADER
                        },
                    )
                } else {
                    (&plugin, shader.as_str())
                };
                let pipelines = self.pipeline_set(pipeline_plugin, pipeline_shader)?;
                let stage_plan = Self::planned_effect_stages(
                    pipeline_plugin,
                    pipeline_shader,
                    &values,
                    pipelines.len(),
                );
                let parameter_count = pipeline_plugin.manifest.parameters.len() as u32;
                (
                    PreparedRoute::Package,
                    pipelines,
                    stage_plan,
                    parameter_count,
                    if uses_histogram {
                        Some((256, 1))
                    } else if pipeline_plugin.manifest.id == crate::effects::EYEDROPPER_FILL_ID
                        && pipeline_shader == include_str!(
                            "../examples/plugins/external-builtin-eyedropper-fill/eyedropper_fill.wgsl"
                        )
                        && plugin_api::shipped_gpu_effect_manifest(crate::effects::EYEDROPPER_FILL_ID)
                            .is_some_and(|manifest| pipeline_plugin.manifest == *manifest)
                    {
                        // Only the first invocation computes the swatch. The
                        // second pass reads texel zero and covers the frame.
                        Some((1, 1))
                    } else {
                        turbulence_cache_layout
                            .map(|layout| (layout.atlas_width, layout.atlas_height))
                    },
                    Some(pipeline_plugin),
                    pipeline_shader,
                )
            };
            let mut cache_uniform_words = None;
            if let Some(pipeline_plugin) = pipeline_plugin {
                if cache_effects.is_some()
                    && !crate::gpu_frame_cse::is_exact_shipped_pure_compute(
                        pipeline_plugin,
                        pipeline_shader,
                    )
                {
                    // Do not serialize per-stage cache words for modified,
                    // third-party, or otherwise ineligible packages.
                    cache_effects = None;
                }
                if let Some(keys) = &mut cache_effects {
                    let time = image.time();
                    let time_seconds = (time.num as f64 / time.den as f64) as f32;
                    let selected = stage_plan
                        .iter()
                        .map(|&stage| u32::try_from(stage).ok())
                        .collect::<Option<Vec<_>>>();
                    let uniforms = stage_plan
                        .iter()
                        .map(|&stage| {
                            std::sync::Arc::<[u32]>::from(effect_uniform_words(
                                width,
                                height,
                                hdr,
                                parameter_count,
                                time_seconds,
                                stage,
                                &values,
                            ))
                        })
                        .collect::<Vec<_>>();
                    let key = selected.and_then(|selected| {
                        crate::gpu_frame_cse::ResolvedEffectKey::for_exact_shipped_package(
                            &id,
                            pipeline_plugin,
                            pipeline_shader,
                            selected,
                            &uniforms,
                        )
                    });
                    if let Some(key) = key {
                        cache_uniform_words = Some(uniforms);
                        keys.push(key);
                    } else {
                        // A single ineligible/modified package opts out the whole
                        // ordered chain; validation and rendering still proceed.
                        cache_effects = None;
                    }
                }
            }
            let cache_eligible_turbulence =
                turbulence_cache_suppresses_fusion(fusion_precision, width, height, depth, &values);
            let fusion_regular_turbulence = mapped_domain.is_none()
                && !route_is_fullwide(&route)
                && exact_turbulence
                && !cache_eligible_turbulence
                && turbulence_cache_layout.is_none()
                && legacy_direct_plugin.is_some()
                && zero_alpha_direct.is_none()
                && pipeline_shader == TURBULENCE_LEGACY_SHADER;
            let fusion_zero_alpha_turbulence = mapped_domain.is_none()
                && !route_is_fullwide(&route)
                && exact_turbulence
                && !cache_eligible_turbulence
                && turbulence_cache_layout.is_none()
                && zero_alpha_direct.is_some()
                && matches!(
                    pipeline_shader,
                    TURBULENCE_LEGACY_ZERO_ALPHA_SHADER | TURBULENCE_Q34_ZERO_ALPHA_SHADER
                );
            let fusion_fixed_q34_turbulence =
                !route_is_fullwide(&route) && fusion_precision == TurbulencePrecision::FixedQ30_34;
            let fusion_exact_hue = is_exact_shipped_hue(&plugin, &shader);
            let fusion_exact_wave = is_exact_shipped_wave(&plugin, &shader);
            let reads_stack_source = id == crate::effects::SOURCE_COMPOSITE_ID
                && shader == include_str!("../examples/plugins/external-builtin-source-composite/source_composite.wgsl")
                && plugin_api::shipped_gpu_effect_manifest(crate::effects::SOURCE_COMPOSITE_ID)
                    .is_some_and(|manifest| plugin.manifest == *manifest);
            prepared.push(PreparedEffect {
                id,
                route,
                pipelines,
                parameter_count,
                values,
                stage_plan,
                cache_uniform_words,
                prepare_extent,
                reads_stack_source,
                uses_histogram,
                fusion_regular_turbulence,
                fusion_zero_alpha_turbulence,
                fusion_fixed_q34_turbulence,
                fusion_exact_hue,
                fusion_exact_wave,
                exact_working_color:crate::project_color::exact_working_effect_package(&plugin,&shader),
                terminal_wave_pipeline: None,
            });
        }
        let cache_effects = cache_effects.map(std::sync::Arc::from);
        if cache_effects.is_none() {
            for effect in &mut prepared {
                effect.cache_uniform_words = None;
            }
        }
        let mut physical_fusions = Vec::new();
        if self.turbulence_hue_fusion_enabled && turbulence_domain.is_none() {
            let mut index = 0;
            while index + 1 < prepared.len() {
                let zero_alpha_variant = prepared[index].fusion_zero_alpha_turbulence;
                let turbulence_variant = prepared[index].fusion_regular_turbulence
                    || zero_alpha_variant
                    || prepared[index].fusion_fixed_q34_turbulence;
                let precision = if prepared[index].fusion_fixed_q34_turbulence {
                    TurbulencePrecision::FixedQ30_34
                } else {
                    TurbulencePrecision::LegacyF32
                };
                let cache_eligible = turbulence_cache_suppresses_fusion(
                    precision,
                    width,
                    height,
                    depth,
                    &prepared[index].values,
                );
                if turbulence_hue_fusion_route_eligible(
                    depth,
                    cache_eligible,
                    prepared[index].prepare_extent.is_some(),
                    turbulence_variant,
                    prepared[index + 1].fusion_exact_hue,
                ) {
                    physical_fusions.push(PhysicalFusionPair {
                        first_index: index,
                        second_index: index + 1,
                        pipeline: self
                            .internal_turbulence_hue_pipeline(zero_alpha_variant, precision)?,
                        terminal_pipeline: None,
                        zero_alpha_variant,
                        precision,
                    });
                    index += 2;
                } else {
                    index += 1;
                }
            }
        }
        let validated_chain = ValidatedEffectChain {
            input_lease: cache_effects.as_ref().map(|_| image.clone()),
            context_identity: std::sync::Arc::as_ptr(&image.context()) as usize,
            texture_identity: std::sync::Arc::as_ptr(&image.texture_arc()) as usize,
            prepared,
            physical_fusions,
            cache_effects,
            turbulence_domain,
            width,
            height,
            hdr,
            depth,
            time: image.time(),
            started,
            reported_effects: effects.iter().map(|effect| effect.kind.clone()).collect(),
        };
        Ok(validated_chain)
    }

    pub(crate) fn dispatch_validated_chain(
        &mut self,
        image: &GpuFrame,
        validated_chain: ValidatedEffectChain,
        cancelled: &dyn Fn() -> bool,
        started: Instant,
    ) -> Result<(GpuFrame, GpuEffectReport)> {
        let (frame, report) =
            self.dispatch_validated_chain_inner(image, validated_chain, cancelled, started, None)?;
        Ok((
            frame.expect("ordinary GPU dispatch returns an owned frame"),
            report,
        ))
    }

    fn dispatch_validated_chain_inner(
        &mut self,
        image: &GpuFrame,
        mut validated_chain: ValidatedEffectChain,
        cancelled: &dyn Fn() -> bool,
        started: Instant,
        terminal_target: Option<&TerminalBlendTarget>,
    ) -> Result<(Option<GpuFrame>, GpuEffectReport)> {
        let width = validated_chain.width;
        let height = validated_chain.height;
        let hdr = validated_chain.hdr;
        let depth = validated_chain.depth;
        if !validated_chain.matches_input(image, hdr, depth)
            || (validated_chain.cache_effects.is_some() && validated_chain.input_lease.is_none())
            || validated_chain.width != image.width()
            || validated_chain.height != image.height()
            || validated_chain.time != image.time()
        {
            return Err(error(
                "GPU_CONTEXT_MISMATCH",
                "gpu-effects",
                "validated effect plan does not match its input frame",
            ));
        }
        if cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-effects",
                "render superseded before GPU dispatch",
            ));
        }
        if let Some(target) = terminal_target {
            let input_texture = image.texture_arc();
            let valid_texture = |texture: &wgpu::Texture, usage: wgpu::TextureUsages| {
                texture.width() == width
                    && texture.height() == height
                    && texture.depth_or_array_layers() == 1
                    && texture.dimension() == wgpu::TextureDimension::D2
                    && texture.mip_level_count() == 1
                    && texture.sample_count() == 1
                    && texture.format() == wgpu::TextureFormat::Rgba32Float
                    && texture.usage().contains(usage)
            };
            if target.width != width
                || target.height != height
                || !matches!(target.blend_mode, 0 | 1 | 2 | 4)
                || !std::sync::Arc::ptr_eq(&target.context, &self.gpu.context)
                || !std::sync::Arc::ptr_eq(&target.context, &image.context())
                || !valid_texture(&target.backdrop, wgpu::TextureUsages::TEXTURE_BINDING)
                || !valid_texture(&target.output, wgpu::TextureUsages::STORAGE_BINDING)
                || std::sync::Arc::ptr_eq(&target.backdrop, &target.output)
                || std::sync::Arc::ptr_eq(&target.backdrop, &input_texture)
                || std::sync::Arc::ptr_eq(&target.output, &input_texture)
            {
                return Err(error(
                    "GPU_CONTEXT_MISMATCH",
                    "gpu-effects.terminal",
                    "canvas target is incompatible, malformed, or aliases an input",
                ));
            }
        }
        let terminal_operation = terminal_target.and_then(|target| {
            // Keep the accepted T/H route's original mode admission unchanged.
            if target.blend_mode <= 2 {
                validated_chain
                    .physical_fusions
                    .iter()
                    .position(|pair| pair.second_index + 1 == validated_chain.prepared.len())
                    .map(|fusion_index| TerminalOperation::TurbulenceHue { fusion_index })
            } else {
                None
            }
            .or_else(|| {
                let effect_index = validated_chain.prepared.len().checked_sub(1)?;
                let effect = validated_chain.prepared.get(effect_index)?;
                (target.blend_mode == 0 || target.blend_mode == 1 || target.blend_mode == 4)
                    .then_some(())?;
                wave_terminal_route_enabled().then_some(())?;
                (depth == 32
                    && effect.fusion_exact_wave
                    && effect.stage_plan.len() == 1
                    && effect.stage_plan[0] == 0)
                    .then_some(TerminalOperation::ShippedWave { effect_index })
            })
        });
        if let Some(TerminalOperation::TurbulenceHue { fusion_index }) = terminal_operation {
            let pair = &validated_chain.physical_fusions[fusion_index];
            let pipeline = self.internal_turbulence_hue_terminal_pipeline(
                pair.zero_alpha_variant,
                pair.precision,
            )?;
            validated_chain.physical_fusions[fusion_index].terminal_pipeline = Some(pipeline);
        } else if let Some(TerminalOperation::ShippedWave { effect_index }) = terminal_operation {
            let pipeline = self.internal_wave_terminal_pipeline()?;
            validated_chain.prepared[effect_index].terminal_wave_pipeline = Some(pipeline);
        }
        if self.frame.is_none()
            || self.frame.as_ref().is_some_and(|frame| {
                frame.current.width() != width || frame.current.height() != height
            })
        {
            self.frame = Some(FrameResources::new(&self.gpu, width, height)?);
        }
        let frame = self.frame.as_ref().unwrap();
        let adapter = self.gpu.info["adapter"]
            .as_str()
            .unwrap_or("unknown")
            .to_owned();
        let terminal_pair = match terminal_operation {
            Some(TerminalOperation::TurbulenceHue { fusion_index }) => {
                validated_chain.physical_fusions.get(fusion_index)
            }
            _ => None,
        };
        let terminal_wave_effect = match terminal_operation {
            Some(TerminalOperation::ShippedWave { effect_index }) => Some(effect_index),
            _ => None,
        };
        let terminal_selected = terminal_operation.is_some();
        if terminal_selected {
            let (precision, zero_alpha_variant) = terminal_pair
                .map_or(("ShippedWaveF32".to_owned(), false), |pair| {
                    (format!("{:?}", pair.precision), pair.zero_alpha_variant)
                });
            record_terminal_event(GpuTerminalFusionEvent {
                width,
                height,
                precision,
                zero_alpha_variant,
                attempted: true,
                submitted: false,
                validation_clean: false,
                device_healthy: false,
                canvas_committed: false,
                logical_result_copy_bytes: 0,
            });
        }
        let _terminal_scope_guard = if terminal_target.is_some() {
            Some(self.gpu.context.pipeline_lock.lock().map_err(|_| {
                error(
                    "GPU_EFFECT_ERROR",
                    "gpu-effects",
                    "GPU pipeline lock poisoned",
                )
            })?)
        } else {
            None
        };
        let mut terminal_scope = terminal_target.map(|_| {
            self.gpu
                .device
                .push_error_scope(wgpu::ErrorFilter::Validation)
        });
        // FrameResources is reusable scratch. Keep the stable caller-owned
        // result allocation, but let the final producer write into it directly.
        let final_dispatch_effect_index = (0..validated_chain.prepared.len()).rev().find(|index| {
            !validated_chain
                .physical_fusions
                .iter()
                .any(|pair| pair.second_index == *index)
        });
        let final_dispatch_stage_count = final_dispatch_effect_index
            .map(|index| {
                if route_is_fullwide(&validated_chain.prepared[index].route)
                    || route_is_q53(&validated_chain.prepared[index].route)
                    || validated_chain
                        .physical_fusions
                        .iter()
                        .any(|pair| pair.first_index == index)
                {
                    1
                } else {
                    validated_chain.prepared[index].stage_plan.len()
                }
            })
            .unwrap_or(0);
        #[cfg(test)]
        let force_legacy_result_copy = FORCE_LEGACY_RESULT_COPY_FOR_TEST.with(std::cell::Cell::get);
        #[cfg(not(test))]
        let force_legacy_result_copy = false;
        let direct_final_output =
            !terminal_selected && !force_legacy_result_copy && final_dispatch_stage_count > 0;
        let result_texture = if terminal_selected {
            None
        } else {
            Some(std::sync::Arc::new(create_frame_texture(
                &self.gpu.context,
                width,
                height,
                "External GPU effect output frame",
            )))
        };
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("External GPU effect chain"),
            });
        let mut current_is_a = true;
        let mut has_internal_output = false;
        let mut effect_passes = 0;
        let mut precision_passes = 0;
        let mut readback_bytes = 0u64;
        let mut uniform_buffers = Vec::new();
        let mut bind_groups = Vec::new();
        for effect_index in 0..validated_chain.prepared.len() {
            if validated_chain
                .physical_fusions
                .iter()
                .any(|pair| pair.second_index == effect_index)
            {
                continue;
            }
            // Move the preflighted quota guard out of the route before taking
            // an immutable effect borrow. The Q53 runtime retains it through
            // its completion/status transaction and defers release on submit.
            let q53_dispatch = match &mut validated_chain.prepared[effect_index].route {
                PreparedRoute::Q53Hybrid(route) => Some((
                    route.params,
                    route.uniform,
                    route.horizontal_layout,
                    route.reservation.take(),
                )),
                _ => None,
            };
            let effect = &validated_chain.prepared[effect_index];
            let fusion = validated_chain
                .physical_fusions
                .iter()
                .find(|pair| pair.first_index == effect_index);
            let fusion_values = fusion.map(|pair| {
                let mut values = effect.values;
                values[11] = validated_chain.prepared[pair.second_index].values[0];
                values
            });
            let dispatch_values = fusion_values.as_ref().unwrap_or(&effect.values);
            let dispatch_parameter_count = if fusion.is_some() {
                12
            } else {
                effect.parameter_count
            };
            let dispatch_stage_count = if fusion.is_some() {
                1
            } else if route_is_fullwide(&effect.route) || route_is_q53(&effect.route) {
                0
            } else {
                effect.stage_plan.len()
            };
            let fused_dispatch_id = fusion.map(|pair| {
                let variant = if pair.zero_alpha_variant {
                    "zero-alpha"
                } else {
                    "regular"
                };
                format!(
                    "fused/{:?}/{variant}/{}/{}",
                    pair.precision, effect.id, validated_chain.prepared[pair.second_index].id
                )
            });
            let dispatch_id = fused_dispatch_id.as_deref().unwrap_or(&effect.id);
            let PreparedEffect {
                id: _,
                route: _,
                pipelines: _,
                parameter_count: _,
                values: _,
                stage_plan: _,
                cache_uniform_words: _,
                prepare_extent,
                reads_stack_source,
                uses_histogram,
                fusion_regular_turbulence: _,
                fusion_zero_alpha_turbulence: _,
                fusion_fixed_q34_turbulence: _,
                fusion_exact_hue: _,
                fusion_exact_wave: _,
                exact_working_color: _,
                terminal_wave_pipeline: _,
            } = effect;
            if cancelled() {
                if let Some(problem) =
                    take_terminal_scope_error(&self.gpu.device, &mut terminal_scope)
                {
                    return Err(error("GPU_EFFECT_ERROR", "gpu-effects.terminal", &problem));
                }
                return Err(error(
                    "RENDER_SUPERSEDED",
                    "gpu-effects",
                    "render superseded during encoding",
                ));
            }
            if let PreparedRoute::FullwideTurbulence(params) = &effect.route {
                if has_internal_output {
                    // Finish the preceding ordinary-effect segment before the
                    // fullwide submission. Queue order keeps its pixels resident.
                    self.gpu.queue.submit([encoder.finish()]);
                    bind_groups.clear();
                    uniform_buffers.clear();
                }
                let source = if !has_internal_output {
                    image.texture()
                } else if current_is_a {
                    &frame.current
                } else {
                    &frame.alternate
                };
                let destination = if direct_final_output
                    && depth == 32
                    && final_dispatch_effect_index == Some(effect_index)
                {
                    result_texture
                        .as_deref()
                        .expect("fullwide direct output has an owned destination")
                } else if current_is_a {
                    &frame.alternate
                } else {
                    &frame.current
                };
                let fullwide_result = self
                    .fullwide_pipeline
                    .as_ref()
                    .expect("fullwide route pipeline was created during preflight")
                    .dispatch_into(crate::fullwide_gpu_runtime::Dispatch {
                        source,
                        destination,
                        source_context: &image.context(),
                        destination_context: &self.gpu.context,
                        params: *params,
                        cancelled,
                        pipeline_lock_held: terminal_target.is_some(),
                    });
                if let Err(problem) = fullwide_result {
                    let outer_scope_problem =
                        take_terminal_scope_error(&self.gpu.device, &mut terminal_scope);
                    let is_cancelled = problem.starts_with("render canceled ");
                    let (code, path) = if is_cancelled && outer_scope_problem.is_none() {
                        ("RENDER_SUPERSEDED", "gpu-effects")
                    } else {
                        ("GPU_EFFECT_ERROR", "gpu-effects.turbulence_noise.fullwide")
                    };
                    let message = outer_scope_problem.map_or(problem.clone(), |scope_problem| {
                        format!(
                            "{problem}; outer terminal validation scope failed: {scope_problem}"
                        )
                    });
                    return Err(error(code, path, &message));
                }
                current_is_a = !current_is_a;
                has_internal_output = true;
                effect_passes += 1;
                // A new encoder ensures no later stage can consume this output
                // until dispatch_into has accepted its four-byte status word.
                encoder = self
                    .gpu
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("External GPU effect chain after fullwide"),
                    });
                let Some(next_readback_bytes) = readback_bytes.checked_add(4) else {
                    let count_error =
                        error("LIMIT_EXCEEDED", "gpu-effects", "readback count overflow");
                    if let Some(problem) =
                        take_terminal_scope_error(&self.gpu.device, &mut terminal_scope)
                    {
                        return Err(error(
                            "GPU_EFFECT_ERROR",
                            "gpu-effects.terminal",
                            &format!(
                                "{count_error}; outer terminal validation scope failed: {problem}"
                            ),
                        ));
                    }
                    return Err(count_error);
                };
                readback_bytes = next_readback_bytes;
            }
            if let Some((params, q53_uniform, horizontal_layout, reservation)) = q53_dispatch {
                let Some(reservation) = reservation else {
                    let reservation_error = error(
                        "GPU_EFFECT_ERROR",
                        "gpu-effects.turbulence_noise.q53",
                        "Q53 transient reservation was already consumed",
                    );
                    if let Some(problem) =
                        take_terminal_scope_error(&self.gpu.device, &mut terminal_scope)
                    {
                        return Err(error(
                            "GPU_EFFECT_ERROR",
                            "gpu-effects.terminal",
                            &format!(
                                "{reservation_error}; outer terminal validation scope failed: {problem}"
                            ),
                        ));
                    }
                    return Err(reservation_error);
                };
                let Some(next_readback_bytes) = readback_bytes.checked_add(4) else {
                    let count_error =
                        error("LIMIT_EXCEEDED", "gpu-effects", "readback count overflow");
                    if let Some(problem) =
                        take_terminal_scope_error(&self.gpu.device, &mut terminal_scope)
                    {
                        return Err(error(
                            "GPU_EFFECT_ERROR",
                            "gpu-effects.terminal",
                            &format!(
                                "{count_error}; outer terminal validation scope failed: {problem}"
                            ),
                        ));
                    }
                    return Err(count_error);
                };
                if has_internal_output {
                    // Preserve ordering with earlier package work. Q53 itself
                    // submits and validates its two-pass transaction.
                    self.gpu.queue.submit([encoder.finish()]);
                    bind_groups.clear();
                    uniform_buffers.clear();
                }
                let source = if !has_internal_output {
                    image.texture()
                } else if current_is_a {
                    &frame.current
                } else {
                    &frame.alternate
                };
                let destination = if current_is_a {
                    &frame.alternate
                } else {
                    &frame.current
                };
                let dispatch = crate::q53_hybrid_runtime::HybridDispatch {
                    source,
                    destination,
                    params,
                    q53_uniform,
                    source_context: &image.context(),
                    destination_context: &self.gpu.context,
                    cancelled,
                    pipeline_lock_held: terminal_target.is_some(),
                    reservation,
                };
                let q53_pipeline = self
                    .q53_pipeline
                    .as_ref()
                    .expect("Q53 route pipeline was created during preflight");
                let q53_result = if let Some(layout) = horizontal_layout {
                    q53_pipeline.dispatch_into_horizontal_cache(dispatch, layout)
                } else {
                    q53_pipeline.dispatch_into(dispatch)
                };
                if let Err(problem) = q53_result {
                    let outer_scope_problem =
                        take_terminal_scope_error(&self.gpu.device, &mut terminal_scope);
                    let is_cancelled = problem.starts_with("render canceled ");
                    let (code, path) = if is_cancelled && outer_scope_problem.is_none() {
                        ("RENDER_SUPERSEDED", "gpu-effects")
                    } else {
                        ("GPU_EFFECT_ERROR", "gpu-effects.turbulence_noise.q53")
                    };
                    let message = outer_scope_problem.map_or_else(|| problem.clone(), |scope_problem| {
                        format!(
                            "Q53 dispatch failed: {problem}; outer terminal validation scope failed: {scope_problem}"
                        )
                    });
                    return Err(error(code, path, &message));
                }
                current_is_a = !current_is_a;
                has_internal_output = true;
                effect_passes += if horizontal_layout.is_some() { 3 } else { 2 };
                readback_bytes = next_readback_bytes;
                encoder = self
                    .gpu
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("External GPU effect chain after Q53 hybrid"),
                    });
            }
            let effect_start = if !has_internal_output {
                image.texture()
            } else if current_is_a {
                &frame.current
            } else {
                &frame.alternate
            };
            let preserve_effect_start =
                fusion.is_none() && dispatch_stage_count > 1 && has_internal_output;
            if preserve_effect_start {
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: effect_start,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &frame.original,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                );
            }
            let original = if *reads_stack_source {
                image.texture()
            } else if preserve_effect_start {
                &frame.original
            } else {
                effect_start
            };
            let histogram = uses_histogram.then(|| {
                effect_passes += 1;
                let bins = self
                    .resident_histogram
                    .as_ref()
                    .expect("resident histogram was preflighted")
                    .encode(&mut encoder, effect_start);
                let tables = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("GPU effect histogram transfer tables"),
                    size: 4096,
                    usage: wgpu::BufferUsages::STORAGE,
                    mapped_at_creation: false,
                });
                (bins, tables)
            });
            for selected_position in 0..dispatch_stage_count {
                let stage = if fusion.is_some() {
                    0
                } else {
                    effect.stage_plan[selected_position]
                };
                let terminal_fusion = fusion.filter(|pair| {
                    matches!(terminal_operation, Some(TerminalOperation::TurbulenceHue { fusion_index })
                        if std::ptr::eq(*pair, &validated_chain.physical_fusions[fusion_index]))
                });
                let terminal_wave = terminal_wave_effect == Some(effect_index)
                    && selected_position + 1 == dispatch_stage_count;
                let pipeline = if terminal_wave {
                    effect
                        .terminal_wave_pipeline
                        .as_ref()
                        .expect("terminal Wave pipeline preflighted")
                        .as_ref()
                } else if let Some(pair) = terminal_fusion {
                    pair.terminal_pipeline
                        .as_ref()
                        .expect("terminal pipeline preflighted for final pair")
                        .as_ref()
                } else {
                    fusion.map_or(&effect.pipelines[stage], |pair| &pair.pipeline)
                };
                let input = if selected_position == 0 {
                    effect_start
                } else if current_is_a {
                    &frame.current
                } else {
                    &frame.alternate
                };
                let ordinary_output = if current_is_a {
                    &frame.alternate
                } else {
                    &frame.current
                };
                let final_effect_stage = direct_final_output
                    && depth == 32
                    && final_dispatch_effect_index == Some(effect_index)
                    && selected_position + 1 == dispatch_stage_count
                    && terminal_fusion.is_none();
                let output = if terminal_fusion.is_some() || terminal_wave {
                    &*terminal_target
                        .expect("terminal operation has a target")
                        .output
                } else if final_effect_stage {
                    result_texture
                        .as_deref()
                        .expect("ordinary direct output has an owned destination")
                } else {
                    ordinary_output
                };
                let time = image.time();
                let time_seconds = (time.num as f64 / time.den as f64) as f32;
                let uncached_uniform_words;
                let uniform_words: &[u32] = if let Some(words) = fusion
                    .is_none()
                    .then_some(effect.cache_uniform_words.as_ref())
                    .flatten()
                    .and_then(|stages| stages.get(selected_position))
                {
                    words
                } else {
                    uncached_uniform_words = effect_uniform_words(
                        width,
                        height,
                        hdr,
                        dispatch_parameter_count,
                        time_seconds,
                        stage,
                        dispatch_values,
                    );
                    &uncached_uniform_words
                };
                let mut uniform_words_owned = uniform_words.to_vec();
                if terminal_fusion.is_some() || terminal_wave {
                    uniform_words_owned[6] = terminal_target.expect("terminal target").blend_mode;
                }
                let uniform = uniform_words_owned
                    .iter()
                    .flat_map(|word| word.to_le_bytes())
                    .collect::<Vec<_>>();
                let uniform_buffer =
                    self.gpu
                        .device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("External effect uniform"),
                            contents: &uniform,
                            usage: wgpu::BufferUsages::UNIFORM,
                        });
                let input_view = input.create_view(&Default::default());
                let output_view = output.create_view(&Default::default());
                let original_view = original.create_view(&Default::default());
                let mut entries = vec![
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&input_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&output_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: uniform_buffer.as_entire_binding(),
                    },
                ];
                // Auto layouts omit WGSL globals that the selected terminal shader does not
                // statically use. The terminal variants declare this immutable texture for
                // ABI parity but do not sample it, so only ordinary pipelines bind slot 3.
                if terminal_fusion.is_none() && !terminal_wave {
                    entries.push(wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&original_view),
                    });
                }
                let backdrop_view =
                    terminal_target.map(|target| target.backdrop.create_view(&Default::default()));
                if terminal_fusion.is_some() || terminal_wave {
                    entries.push(wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(
                            backdrop_view.as_ref().unwrap(),
                        ),
                    });
                }
                if let Some((bins, tables)) = &histogram {
                    entries.push(wgpu::BindGroupEntry {
                        binding: 4,
                        resource: bins.as_entire_binding(),
                    });
                    entries.push(wgpu::BindGroupEntry {
                        binding: 5,
                        resource: tables.as_entire_binding(),
                    });
                }
                let layout = if terminal_fusion.is_some() || terminal_wave {
                    pipeline.get_bind_group_layout(0)
                } else if *uses_histogram {
                    self.histogram_effect_layout
                        .as_ref()
                        .expect("histogram layout was preflighted")
                        .clone()
                } else {
                    self.effect_bind_group_layout.clone()
                };
                let bind_group = self
                    .gpu
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some(dispatch_id),
                        layout: &layout,
                        entries: &entries,
                    });
                let pass_label = if fusion.is_some() {
                    format!("effect/{dispatch_id}/main")
                } else {
                    format!("effect/{dispatch_id}/{stage}")
                };
                let timestamp_token = self.gpu.context.compute_pass_timestamp_writes(&pass_label);
                let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some(dispatch_id),
                        timestamp_writes,
                    });
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    let (dispatch_width, dispatch_height) = if stage == 0 && fusion.is_none() {
                        (*prepare_extent).unwrap_or((width, height))
                    } else {
                        (width, height)
                    };
                    pass.dispatch_workgroups(
                        dispatch_width.div_ceil(8),
                        dispatch_height.div_ceil(8),
                        1,
                    );
                }
                uniform_buffers.push(uniform_buffer);
                bind_groups.push(bind_group);
                current_is_a = !current_is_a;
                has_internal_output = true;
                effect_passes += 1;
            }
            if depth != 32 {
                let input = if current_is_a {
                    &frame.current
                } else {
                    &frame.alternate
                };
                let ordinary_output = if current_is_a {
                    &frame.alternate
                } else {
                    &frame.current
                };
                let output = if direct_final_output
                    && depth != 32
                    && final_dispatch_effect_index == Some(effect_index)
                {
                    result_texture
                        .as_deref()
                        .expect("ordinary direct output has an owned destination")
                } else {
                    ordinary_output
                };
                let uniform = [width, height, depth, 0]
                    .into_iter()
                    .flat_map(u32::to_le_bytes)
                    .collect::<Vec<_>>();
                let uniform_buffer =
                    self.gpu
                        .device
                        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("Effect precision boundary"),
                            contents: &uniform,
                            usage: wgpu::BufferUsages::UNIFORM,
                        });
                let input_view = input.create_view(&Default::default());
                let output_view = output.create_view(&Default::default());
                let bind_group = self
                    .gpu
                    .device
                    .create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Effect precision boundary"),
                        layout: &self.precision_pipeline.get_bind_group_layout(0),
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(&input_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(&output_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: uniform_buffer.as_entire_binding(),
                            },
                        ],
                    });
                let timestamp_token = self
                    .gpu
                    .context
                    .compute_pass_timestamp_writes(&format!("effect/{dispatch_id}/precision"));
                let timestamp_writes = timestamp_token.as_ref().map(|token| token.descriptor());
                {
                    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some("Precision boundary"),
                        timestamp_writes,
                    });
                    pass.set_pipeline(&self.precision_pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
                }
                uniform_buffers.push(uniform_buffer);
                bind_groups.push(bind_group);
                current_is_a = !current_is_a;
                precision_passes += 1;
            }
            // The next logical effect's loop iteration retains the existing cancellation boundary.
        }
        let output = if current_is_a {
            &frame.current
        } else {
            &frame.alternate
        };
        if !direct_final_output {
            if let Some(result_texture) = &result_texture {
                encoder.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: output,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: result_texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        drop(bind_groups);
        drop(uniform_buffers);
        if cancelled() {
            if let Some(problem) = take_terminal_scope_error(&self.gpu.device, &mut terminal_scope)
            {
                return Err(error("GPU_EFFECT_ERROR", "gpu-effects.terminal", &problem));
            }
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-effects",
                "render superseded before submission",
            ));
        }
        self.gpu.queue.submit([encoder.finish()]);
        if terminal_selected {
            update_latest_terminal_event(width, height, |event| event.submitted = true);
        }
        if let Some(problem) = take_terminal_scope_error(&self.gpu.device, &mut terminal_scope) {
            return Err(error("GPU_EFFECT_ERROR", "gpu-effects.terminal", &problem));
        }
        if terminal_selected {
            update_latest_terminal_event(width, height, |event| event.validation_clean = true);
        }
        self.gpu
            .context
            .ensure_healthy()
            .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-effects.terminal", &message))?;
        if terminal_selected {
            update_latest_terminal_event(width, height, |event| event.device_healthy = true);
        }
        #[cfg(test)]
        let forced_late_cancel =
            CANCEL_TERMINAL_AFTER_SUBMIT_FOR_TEST.with(|cancel| cancel.replace(false));
        #[cfg(not(test))]
        let forced_late_cancel = false;
        if forced_late_cancel || cancelled() {
            return Err(error(
                "RENDER_SUPERSEDED",
                "gpu-effects",
                "render superseded after GPU submission and validation; submitted GPU work was not preempted",
            ));
        }
        let validated = terminal_selected;
        let output_frame = result_texture
            .map(|texture| {
                GpuFrame::from_texture(
                    self.gpu.context.clone(),
                    texture,
                    width,
                    height,
                    image.time(),
                    image.role(),
                    depth as u8,
                    hdr,
                )
            })
            .transpose()?;
        Ok((
            output_frame,
            GpuEffectReport {
                effects: validated_chain.reported_effects,
                routes: validated_chain.prepared.iter().map(report_route).collect(),
                width,
                height,
                effect_passes,
                precision_passes,
                upload_bytes: 0,
                readback_bytes,
                completion_waited: readback_bytes != 0,

                elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
                adapter,
                result_copy_bytes: if terminal_selected || direct_final_output {
                    0
                } else {
                    u64::from(width) * u64::from(height) * 16
                },
                terminal_blend_submitted: terminal_selected,
                terminal_blend_validated: validated,
                terminal_blend_device_healthy: validated,
                terminal_blend_committed: false,
            },
        ))
    }
}

static RUNTIME: OnceLock<Mutex<std::result::Result<Runtime, String>>> = OnceLock::new();

fn with_runtime<T>(run: impl FnOnce(&mut Runtime) -> Result<T>) -> Result<T> {
    let runtime = RUNTIME.get_or_init(|| Mutex::new(Runtime::new().map_err(|e| e.to_string())));
    let mut runtime = runtime.lock().map_err(|_| {
        error(
            "GPU_EFFECT_ERROR",
            "gpu-effects",
            "GPU runtime lock poisoned",
        )
    })?;
    match &mut *runtime {
        Ok(runtime) => run(runtime),
        Err(message) => Err(error("GPU_EFFECT_UNAVAILABLE", "gpu-effects", message)),
    }
}

/// Resolve a full effect chain for a render-job cache lookup. This returns
/// only after all schemas, shaders, and actual selected stage plans are valid.
pub(crate) fn resolve_validated_effect_chain(
    image: &GpuFrame,
    effects: &[Effect],
    hdr: bool,
    depth: u32,
    cancelled: &dyn Fn() -> bool,
    build_cache_key: bool,
) -> Result<ValidatedEffectChain> {
    resolve_validated_effect_chain_with_turbulence_domain(
        image,
        effects,
        hdr,
        depth,
        None,
        cancelled,
        build_cache_key,
    )
}

pub(crate) fn resolve_validated_effect_chain_with_turbulence_domain(
    image: &GpuFrame,
    effects: &[Effect],
    hdr: bool,
    depth: u32,
    turbulence_domain: Option<&TurbulenceDomain>,
    cancelled: &dyn Fn() -> bool,
    build_cache_key: bool,
) -> Result<ValidatedEffectChain> {
    let turbulence_domain = turbulence_domain
        .copied()
        .map(TurbulenceDomain::validated)
        .transpose()?;
    with_runtime(|runtime| {
        runtime.resolve_effect_chain_with_turbulence_domain(
            image,
            effects,
            hdr,
            depth,
            turbulence_domain.as_ref(),
            cancelled,
            build_cache_key,
        )
    })
}

/// Dispatch the same opaque plan returned by `resolve_validated_effect_chain`.
/// The frame identity is checked before any encoding; callers cannot substitute
/// another frame after performing a cache lookup.
pub(crate) fn dispatch_resolved_effect_chain(
    image: &GpuFrame,
    chain: ValidatedEffectChain,
    cancelled: &dyn Fn() -> bool,
) -> Result<(GpuFrame, GpuEffectReport)> {
    dispatch_resolved_effect_chain_with_turbulence_domain(image, chain, None, cancelled)
}

pub(crate) fn dispatch_resolved_effect_chain_with_turbulence_domain(
    image: &GpuFrame,
    chain: ValidatedEffectChain,
    turbulence_domain: Option<&TurbulenceDomain>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(GpuFrame, GpuEffectReport)> {
    let requested = turbulence_domain
        .copied()
        .map(TurbulenceDomain::validated)
        .transpose()?;
    ensure_validated_domain_matches(chain.turbulence_domain, requested)?;
    let started = chain.started;
    let result =
        with_runtime(|runtime| runtime.dispatch_validated_chain(image, chain, cancelled, started))?;
    record_report(&result.1);
    Ok(result)
}

fn ensure_validated_domain_matches(
    validated: Option<TurbulenceDomain>,
    requested: Option<TurbulenceDomain>,
) -> Result<()> {
    if validated != requested {
        return Err(error(
            "GPU_CONTEXT_MISMATCH",
            "gpu-effects.turbulence-domain",
            "dispatch domain differs from the validated effect-chain domain",
        ));
    }
    Ok(())
}

pub(crate) fn record_terminal_canvas_commit(report: &GpuEffectReport) {
    if report.terminal_blend_submitted
        && report.terminal_blend_validated
        && report.terminal_blend_device_healthy
    {
        update_latest_terminal_event(report.width, report.height, |event| {
            event.canvas_committed = true
        });
    }
}

pub(crate) fn dispatch_resolved_effect_chain_terminal(
    image: &GpuFrame,
    chain: ValidatedEffectChain,
    target: &TerminalBlendTarget,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Option<GpuFrame>, GpuEffectReport)> {
    let started = chain.started;
    with_runtime(|runtime| {
        runtime.dispatch_validated_chain_inner(image, chain, cancelled, started, Some(target))
    })
}

pub fn apply_effect(
    image: &mut Image,
    effect: &Effect,
    hdr: bool,
    depth: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuEffectReport> {
    apply_chain(image, std::slice::from_ref(effect), hdr, depth, cancelled)
}

pub fn apply_chain(
    image: &mut Image,
    effects: &[Effect],
    hdr: bool,
    depth: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuEffectReport> {
    let started = Instant::now();
    let input = GpuFrame::upload_image(image, depth as u8, hdr)?;
    let (output, mut report) =
        with_runtime(|runtime| runtime.process_frame(&input, effects, hdr, depth, cancelled))?;
    let output = output.readback_image()?;
    image.pixels = output.pixels;
    report.upload_bytes = image.width as u64 * image.height as u64 * 16;
    report.readback_bytes = (image.width as u64)
        .checked_mul(image.height as u64)
        .and_then(|pixels| pixels.checked_mul(16))
        .and_then(|bytes| bytes.checked_add(report.readback_bytes))
        .ok_or_else(|| error("LIMIT_EXCEEDED", "gpu-effects", "readback count overflow"))?;
    report.completion_waited = true;
    report.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    record_report(&report);
    Ok(report)
}

/// Apply one or more contiguous effects to a device-resident frame. The
/// returned frame owns a dedicated output texture so later runtime reuse
/// cannot mutate it while downstream queue work is pending.
pub fn apply_chain_frame(
    frame: &GpuFrame,
    effects: &[Effect],
    hdr: bool,
    depth: u32,
    cancelled: &dyn Fn() -> bool,
) -> Result<(GpuFrame, GpuEffectReport)> {
    let result =
        with_runtime(|runtime| runtime.process_frame(frame, effects, hdr, depth, cancelled))?;
    record_report(&result.1);
    Ok(result)
}

/// Host-certified working-space chain: validate actual loaded immutable
/// package bytes and refuse modified/unqualified operators before dispatch.
pub(crate) fn apply_exact_working_chain_frame(frame:&GpuFrame,effects:&[Effect],depth:u32,cancelled:&dyn Fn()->bool)->Result<(GpuFrame,GpuEffectReport)>{
    let chain=resolve_validated_effect_chain(frame,effects,depth==32,depth,cancelled,false)?;
    if chain.prepared.iter().any(|effect|!effect.exact_working_color){return Err(error("UNSUPPORTED_PROJECT_WORKING_SPACE","effect chain","Only exact shipped Invert/Blur packages are certified for selected working-space values"));}
    dispatch_resolved_effect_chain(frame,chain,cancelled)
}

/// Apply a chain with an explicit layer-local coordinate domain for the exact
/// shipped Turbulence effect. Every other effect and `None` call retains the
/// existing coordinate path.
pub fn apply_chain_frame_with_turbulence_domain(
    frame: &GpuFrame,
    effects: &[Effect],
    hdr: bool,
    depth: u32,
    turbulence_domain: Option<&TurbulenceDomain>,
    cancelled: &dyn Fn() -> bool,
) -> Result<(GpuFrame, GpuEffectReport)> {
    let turbulence_domain = turbulence_domain
        .copied()
        .map(TurbulenceDomain::validated)
        .transpose()?;
    let result = with_runtime(|runtime| {
        runtime.process_frame_with_turbulence_domain(
            frame,
            effects,
            hdr,
            depth,
            turbulence_domain.as_ref(),
            cancelled,
        )
    })?;
    record_report(&result.1);
    Ok(result)
}

pub fn is_gpu_effect(id: &str) -> bool {
    package_id_for_effect(id).is_some()
}

#[cfg(test)]
mod frame_cse_dispatch_tests {
    use super::*;

    struct ForceFullwideRouteGuard(bool);

    impl ForceFullwideRouteGuard {
        fn new() -> Self {
            Self(FORCE_FULLWIDE_TURBULENCE_FOR_TEST.with(|value| value.replace(true)))
        }
    }

    impl Drop for ForceFullwideRouteGuard {
        fn drop(&mut self) {
            FORCE_FULLWIDE_TURBULENCE_FOR_TEST.with(|value| value.set(self.0));
        }
    }

    struct ForceTurbulenceCacheRouteGuard(bool);

    impl ForceTurbulenceCacheRouteGuard {
        fn new() -> Self {
            Self(FORCE_TURBULENCE_CACHE_FOR_TEST.with(|value| value.replace(true)))
        }
    }

    impl Drop for ForceTurbulenceCacheRouteGuard {
        fn drop(&mut self) {
            FORCE_TURBULENCE_CACHE_FOR_TEST.with(|value| value.set(self.0));
        }
    }

    fn fullwide_cpu_reference_effects(
        effects: &[crate::document::Effect],
    ) -> Vec<crate::document::Effect> {
        effects
            .iter()
            .cloned()
            .map(|mut effect| {
                // The canonical GPU-only package ID is intentionally unknown to the
                // CPU named-reference evaluator; run the identical controls through
                // its shipped legacy Turbulence implementation before registry setup.
                effect.kind = "turbulence_noise".into();
                effect
            })
            .collect()
    }

    fn assert_fullwide_cpu_reference_changed(source: &Image, expected: &Image) {
        assert!(
            source
                .pixels
                .iter()
                .zip(&expected.pixels)
                .any(|(before, after)| before[..3]
                    .iter()
                    .zip(&after[..3])
                    .any(|(a, b)| a.to_bits() != b.to_bits())),
            "CPU turbulence reference must change at least one RGB value"
        );
    }

    fn apply_cpu_precision_for_fullwide_test(image: &mut Image, depth: u32) -> crate::Result<()> {
        let mut document = crate::editor::blank();
        crate::precision::set(&mut document, depth)?;
        for pixel in &mut image.pixels {
            crate::precision::pixel(&document, pixel);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU backend; verifies the 32-bpc Q34 1..4 route and leaves the 8/16-bpc routes unchanged"]
    fn native_q34_one_to_four_octaves_selects_only_the_32bpc_route() -> crate::Result<()> {
        let _packages = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new()?;
        let cancelled = || false;
        for octaves in 1..=4 {
            let effects = host_fusion_effects(50_000.0, 0.625, f64::from(octaves), 2.0);
            let frame = GpuFrame::upload_image(&host_fusion_test_image(false), 32, false)?;
            let plan =
                runtime.resolve_effect_chain(&frame, &effects, false, 32, &cancelled, false)?;
            assert!(matches!(&plan.prepared[0].route, PreparedRoute::Package));
            assert!(
                plan.prepared[0].fusion_fixed_q34_turbulence,
                "octaves={octaves}"
            );
            assert!(
                plan.prepared[0].prepare_extent.is_none(),
                "small frame does not use cache"
            );
            let (_, report) =
                runtime.dispatch_validated_chain(&frame, plan, &cancelled, Instant::now())?;
            assert_eq!(report.effect_passes, 1, "octaves={octaves}");
            assert_eq!(report.precision_passes, 0, "octaves={octaves}");

            for depth in [8u8, 16u8] {
                let frame_depth =
                    GpuFrame::upload_image(&host_fusion_test_image(false), depth, false)?;
                let plan_depth = runtime.resolve_effect_chain(
                    &frame_depth,
                    &effects,
                    false,
                    u32::from(depth),
                    &cancelled,
                    false,
                )?;
                assert!(
                    !plan_depth.prepared[0].fusion_fixed_q34_turbulence,
                    "{depth}-bpc Q is not admitted"
                );
                assert!(
                    matches!(
                        &plan_depth.prepared[0].route,
                        PreparedRoute::FullwideTurbulence(_)
                    ),
                    "the pre-existing {depth}-bpc precision route remains selected"
                );
            }
        }
        let frame = GpuFrame::upload_image(&host_fusion_test_image(false), 32, false)?;
        let low_wide_effects = host_fusion_effects(100_000.0, 0.625, 4.0, 2.0);
        let low_wide_plan = runtime.resolve_effect_chain(
            &frame,
            &low_wide_effects,
            false,
            32,
            &cancelled,
            false,
        )?;
        assert!(!low_wide_plan.prepared[0].fusion_fixed_q34_turbulence);
        assert!(low_wide_plan.prepared[0].prepare_extent.is_none());
        assert!(matches!(
            &low_wide_plan.prepared[0].route,
            PreparedRoute::FullwideTurbulence(_)
        ));
        let wide_effects = host_fusion_effects(100_000.0, 0.625, 8.0, 4.0);
        let wide_plan =
            runtime.resolve_effect_chain(&frame, &wide_effects, false, 32, &cancelled, false)?;
        assert!(!wide_plan.prepared[0].fusion_fixed_q34_turbulence);
        assert!(wide_plan.prepared[0].prepare_extent.is_none());
        assert!(matches!(
            &wide_plan.prepared[0].route,
            PreparedRoute::FullwideTurbulence(_)
        ));
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU backend; verifies the production Fullwide runtime route and its existing precision boundary against the CPU reference"]
    fn native_runtime_fullwide_matches_cpu_reference_at_8_16_32bpc_hdr_and_sdr() -> crate::Result<()>
    {
        let _fullwide_route = ForceFullwideRouteGuard::new();
        // Build the authoritative CPU references before installing external WGSL packages;
        // otherwise effects::try_apply_precision selects the external worker route.
        let cancelled = || false;
        let mut cases = Vec::with_capacity(6);
        for hdr in [false, true] {
            for depth in [8u32, 16, 32] {
                let source = host_fusion_test_image(hdr);
                let effects = [host_fusion_effects(50_000.0, 0.625, 4.0, 2.0)
                    .into_iter()
                    .next()
                    .expect("Fullwide Turbulence fixture")];
                let mut expected = source.clone();
                let cpu_effects = fullwide_cpu_reference_effects(&effects);
                crate::effects::try_apply_precision(&mut expected, &cpu_effects, hdr)
                    .expect("independent CPU turbulence reference succeeds");
                assert_fullwide_cpu_reference_changed(&source, &expected);
                apply_cpu_precision_for_fullwide_test(&mut expected, depth)?;
                cases.push((hdr, depth, source, expected, effects));
            }
        }
        let _packages = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new()?;
        for (hdr, depth, source, expected, effects) in cases {
            let frame = GpuFrame::upload_image(&source, depth as u8, hdr)?;
            let input_before = frame
                .readback_image()?
                .pixels
                .iter()
                .flatten()
                .map(|value| value.to_bits())
                .collect::<Vec<_>>();
            let plan =
                runtime.resolve_effect_chain(&frame, &effects, hdr, depth, &cancelled, false)?;
            assert!(matches!(
                &plan.prepared[0].route,
                PreparedRoute::FullwideTurbulence(_)
            ));
            let (output, report) =
                runtime.dispatch_validated_chain(&frame, plan, &cancelled, Instant::now())?;
            assert_eq!(report.effect_passes, 1);
            assert_eq!(report.precision_passes, if depth == 32 { 0 } else { 1 });
            assert_eq!(
                report.readback_bytes, 4,
                "only the shader-status word is read back"
            );
            assert!(report.completion_waited);
            assert_eq!(report.result_copy_bytes, 0);
            let actual = output.readback_image()?;
            assert_eq!(actual.pixels.len(), expected.pixels.len());
            for (pixel, (actual, expected)) in
                actual.pixels.iter().zip(expected.pixels.iter()).enumerate()
            {
                for channel in 0..4 {
                    assert_eq!(
                        actual[channel].to_bits(),
                        expected[channel].to_bits(),
                        "depth={depth} HDR={hdr} pixel={pixel} channel={channel}"
                    );
                }
            }
            let input_after = frame
                .readback_image()?
                .pixels
                .iter()
                .flatten()
                .map(|value| value.to_bits())
                .collect::<Vec<_>>();
            assert_eq!(input_after, input_before, "input frame is immutable");
        }
        Ok(())
    }

    fn q53_identity_effect() -> Effect {
        let mut effect = crate::effects::default_effect(TURBULENCE_NOISE_ID);
        effect.amount = 0.625;
        effect.params.insert("scale".into(), 70.0);
        effect.params.insert("speed".into(), 0.0);
        effect.params.insert("seed".into(), 37.0);
        effect.params.insert("octaves".into(), 4.0);
        effect.params.insert("lacunarity".into(), 2.0);
        effect.params.insert("persistence".into(), 0.5);
        effect.params.insert("offset_x".into(), 0.0);
        effect.params.insert("offset_y".into(), 0.0);
        effect.params.insert("rotation".into(), 0.0);
        effect.params.insert("phase".into(), 0.0);
        effect
    }

    fn q53_test_dispatch<'a>(
        source: &'a GpuFrame,
        destination: &'a GpuFrame,
        source_context: &'a std::sync::Arc<crate::gpu_context::GpuContext>,
        destination_context: &'a std::sync::Arc<crate::gpu_context::GpuContext>,
        params: crate::fullwide_turbulence::WideParams,
        q53_uniform: crate::q53_hybrid_runtime::Q53Uniform,
        cancelled: &'a dyn Fn() -> bool,
    ) -> crate::Result<crate::q53_hybrid_runtime::HybridDispatch<'a>> {
        let reservation_bytes = crate::q53_hybrid_runtime::q53_transient_reservation_bytes(
            params,
            &source_context.device.limits(),
        )
        .ok_or_else(|| {
            error(
                "GPU_EFFECT_ERROR",
                "q53-test.dispatch",
                "test Q53 reservation does not fit device limits",
            )
        })?;
        let reservation = source_context
            .reserve_transient(reservation_bytes, "Q53 native test dispatch")
            .map_err(|problem| {
                error(
                    "GPU_EFFECT_ERROR",
                    "q53-test.dispatch",
                    &problem.to_string(),
                )
            })?;
        Ok(crate::q53_hybrid_runtime::HybridDispatch {
            source: source.texture(),
            destination: destination.texture(),
            params,
            q53_uniform,
            source_context,
            destination_context,
            cancelled,
            pipeline_lock_held: false,
            reservation,
        })
    }

    fn assert_q53_test_images_bitwise(label: &str, actual: &Image, expected: &Image) {
        assert_eq!(
            (actual.width, actual.height),
            (expected.width, expected.height),
            "{label}"
        );
        assert_eq!(actual.pixels.len(), expected.pixels.len(), "{label}");
        for (pixel, (actual, expected)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
            for channel in 0..4 {
                assert_eq!(
                    actual[channel].to_bits(),
                    expected[channel].to_bits(),
                    "{label} pixel={pixel} channel={channel}"
                );
            }
        }
    }

    #[test]
    #[ignore = "native GPU; exercises Q53 mixed/uncertain/invalid records and dispatch preflight safety"]
    fn native_q53_test_record_matrix_preserves_fullwide_and_rejects_invalid_dispatches(
    ) -> crate::Result<()> {
        let _packages = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new()?;
        let source = host_fusion_test_image(false);
        let frame = GpuFrame::upload_image(&source, 8, false)?;
        let frame_context = frame.context();
        let runtime_context = runtime.gpu.context.clone();
        let effect = q53_identity_effect();
        let not_cancelled = || false;
        let plan = runtime.resolve_effect_chain(
            &frame,
            std::slice::from_ref(&effect),
            false,
            8,
            &not_cancelled,
            false,
        )?;
        let params = match &plan.prepared[0].route {
            PreparedRoute::Q53Hybrid(prepared) => prepared.params,
            _ => panic!("default Q53 control must select the hybrid route"),
        };
        drop(plan);
        let q53_uniform = crate::q53_hybrid_runtime::prepare_q53_uniform(params)
            .expect("preflighted Q53 controls must pack");
        if runtime.fullwide_pipeline.is_none() {
            runtime.fullwide_pipeline = Some(
                crate::fullwide_gpu_runtime::Pipeline::new(runtime.gpu.context.clone()).map_err(
                    |problem| error("GPU_EFFECT_SHADER_INVALID", "q53-test.fullwide", &problem),
                )?,
            );
        }
        let pipeline = runtime
            .q53_pipeline
            .as_ref()
            .expect("Q53 pipeline must be constructed by preflight");
        let fullwide_target = GpuFrame::upload_image(&source, 32, false)?;
        runtime
            .fullwide_pipeline
            .as_ref()
            .expect("Fullwide comparison pipeline")
            .dispatch_into(crate::fullwide_gpu_runtime::Dispatch {
                source: frame.texture(),
                destination: fullwide_target.texture(),
                source_context: &frame.context(),
                destination_context: &runtime.gpu.context,
                params,
                cancelled: &not_cancelled,
                pipeline_lock_held: false,
            })
            .map_err(|problem| error("GPU_EFFECT_ERROR", "q53-test.fullwide", &problem))?;

        let output = GpuFrame::upload_image(&source, 32, false)?;
        let natural = pipeline
            .dispatch_into(q53_test_dispatch(
                &frame,
                &output,
                &frame_context,
                &runtime_context,
                params,
                q53_uniform,
                &not_cancelled,
            )?)
            .map_err(|problem| error("GPU_EFFECT_ERROR", "q53-test.natural", &problem));
        natural?;
        let fullwide_image = fullwide_target.readback_image()?;
        let natural_image = output.readback_image()?;
        assert_q53_test_images_bitwise(
            "natural Q53 dispatch vs Fullwide control before forced overrides",
            &natural_image,
            &fullwide_image,
        );
        for mode in [0u32, 1] {
            let dispatch = q53_test_dispatch(
                &frame,
                &output,
                &frame_context,
                &runtime_context,
                params,
                q53_uniform,
                &not_cancelled,
            )?;
            let counts = pipeline
                .dispatch_into_with_test_record_override(dispatch, mode)
                .map_err(|problem| error("GPU_EFFECT_ERROR", "q53-test.override", &problem))?;
            let total = source.width * source.height;
            if mode == 0 {
                assert_eq!(counts, [0, total], "mode 0 forces every record uncertain");
            } else {
                assert!(
                    counts[0] > 0 && counts[1] > 0,
                    "mode 1 forces mixed records"
                );
                assert_eq!(counts[0] + counts[1], total);
            }
            assert_q53_test_images_bitwise(
                "Q53 test override vs Fullwide control",
                &fullwide_image,
                &output.readback_image()?,
            );
        }
        for mode in [2u32, 3] {
            let dispatch = q53_test_dispatch(
                &frame,
                &output,
                &frame_context,
                &runtime_context,
                params,
                q53_uniform,
                &not_cancelled,
            )?;
            assert!(
                pipeline
                    .dispatch_into_with_test_record_override(dispatch, mode)
                    .is_err(),
                "mode {mode} injects an invalid or unknown record and must fail closed"
            );
        }
        let dispatch = q53_test_dispatch(
            &frame,
            &output,
            &frame_context,
            &runtime_context,
            params,
            q53_uniform,
            &not_cancelled,
        )?;
        assert!(
            pipeline
                .dispatch_into_with_test_record_override(dispatch, 4)
                .is_err(),
            "unknown host test mode is refused before submission"
        );

        let expected_bytes = crate::q53_hybrid_runtime::q53_transient_reservation_bytes(
            params,
            &frame.context().device.limits(),
        )
        .expect("fixture reservation fits");
        let undersized = frame
            .context()
            .reserve_transient(expected_bytes - 1, "Q53 undersized guard test")
            .map_err(|problem| {
                error(
                    "GPU_EFFECT_ERROR",
                    "q53-test.reservation",
                    &problem.to_string(),
                )
            })?;
        let mismatch = crate::q53_hybrid_runtime::HybridDispatch {
            source: frame.texture(),
            destination: output.texture(),
            params,
            q53_uniform,
            source_context: &frame_context,
            destination_context: &runtime_context,
            cancelled: &not_cancelled,
            pipeline_lock_held: false,
            reservation: undersized,
        };
        assert!(
            pipeline.dispatch_into(mismatch).is_err(),
            "undersized transient guards must fail before GPU allocation"
        );
        assert!(
            pipeline
                .dispatch_into(q53_test_dispatch(
                    &frame,
                    &frame,
                    &frame_context,
                    &runtime_context,
                    params,
                    q53_uniform,
                    &not_cancelled,
                )?)
                .is_err(),
            "aliased source and destination handles must be refused"
        );
        let size_mismatch_image = Image {
            role: source.role,
            width: 1,
            height: 1,
            time: source.time,
            pixels: vec![[0.0; 4]],
        };
        let size_mismatch = GpuFrame::upload_image(&size_mismatch_image, 32, false)?;
        assert!(
            pipeline
                .dispatch_into(q53_test_dispatch(
                    &frame,
                    &size_mismatch,
                    &frame_context,
                    &runtime_context,
                    params,
                    q53_uniform,
                    &not_cancelled,
                )?)
                .is_err(),
            "extent mismatch must be refused before allocation"
        );
        let foreign_context = crate::gpu_context::GpuContext::standalone().map_err(|problem| {
            error(
                "GPU_EFFECT_ERROR",
                "q53-test.foreign-context",
                &problem.to_string(),
            )
        })?;
        let foreign_bytes = crate::q53_hybrid_runtime::q53_transient_reservation_bytes(
            params,
            &foreign_context.device.limits(),
        )
        .expect("foreign device test allocation fits");
        let foreign_reservation = foreign_context
            .reserve_transient(foreign_bytes, "Q53 foreign context rejection")
            .map_err(|problem| {
                error(
                    "GPU_EFFECT_ERROR",
                    "q53-test.foreign-context",
                    &problem.to_string(),
                )
            })?;
        let foreign_dispatch = crate::q53_hybrid_runtime::HybridDispatch {
            source: frame.texture(),
            destination: output.texture(),
            params,
            q53_uniform,
            source_context: &foreign_context,
            destination_context: &runtime_context,
            cancelled: &not_cancelled,
            pipeline_lock_held: false,
            reservation: foreign_reservation,
        };
        assert!(
            pipeline.dispatch_into(foreign_dispatch).is_err(),
            "foreign GPU context must be refused"
        );
        assert!(
            pipeline
                .dispatch_into(q53_test_dispatch(
                    &frame,
                    &output,
                    &frame_context,
                    &runtime_context,
                    params,
                    q53_uniform,
                    &|| true,
                )?)
                .is_err(),
            "pre-submit cancellation must be refused"
        );
        if frame_context
            .device_features
            .contains(wgpu::Features::TIMESTAMP_QUERY)
        {
            let cost = pipeline
                .dispatch_into_with_cost_diagnostic(q53_test_dispatch(
                    &frame,
                    &output,
                    &frame_context,
                    &runtime_context,
                    params,
                    q53_uniform,
                    &not_cancelled,
                )?)
                .map_err(|problem| error("GPU_EFFECT_ERROR", "q53-test.cost", &problem))?;
            assert_eq!(
                cost.certified_pixels + cost.uncertain_pixels + cost.invalid_or_unknown_pixels,
                source.width * source.height
            );
            assert_eq!(cost.invalid_or_unknown_pixels, 0);
            assert!(cost.certified_pixels > 0);
            assert!(cost.certifier_ms > 0.0 && cost.hybrid_ms > 0.0);
            assert!(cost.timestamp_period_ns.is_finite() && cost.timestamp_period_ns > 0.0);
            let max_uncertain_groups = source.width.div_ceil(8) * source.height.div_ceil(8);
            assert!(cost.workgroups_with_uncertain <= max_uncertain_groups);
            if cost.uncertain_pixels > 0 {
                assert!(cost.workgroups_with_uncertain > 0);
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "native GPU; checks normal 8/16-bpc Q53 production selection, Fullwide control, fallback, and cancellation cleanup"]
    fn native_runtime_q53_default_selection_and_refusal_controls() -> crate::Result<()> {
        // Build every CPU expected image before external WGSL registration so
        // the named-reference path remains the independent bundled evaluator.
        let effects = [q53_identity_effect()];
        let cancelled = || false;
        let mut cases = Vec::new();
        for hdr in [false, true] {
            for depth in [8u32, 16] {
                let source = host_fusion_test_image(hdr);
                let mut expected = source.clone();
                let cpu_effects = fullwide_cpu_reference_effects(&effects);
                crate::effects::try_apply_precision(&mut expected, &cpu_effects, hdr)
                    .expect("independent CPU Turbulence reference succeeds");
                assert_fullwide_cpu_reference_changed(&source, &expected);
                apply_cpu_precision_for_fullwide_test(&mut expected, depth)?;
                cases.push((hdr, depth, source, expected));
            }
        }
        let _packages = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new()?;
        for (hdr, depth, source, expected) in cases {
            let frame = GpuFrame::upload_image(&source, depth as u8, hdr)?;
            let input_before = frame
                .readback_image()?
                .pixels
                .iter()
                .flatten()
                .map(|value| value.to_bits())
                .collect::<Vec<_>>();
            let plan =
                runtime.resolve_effect_chain(&frame, &effects, hdr, depth, &cancelled, false)?;
            assert!(matches!(
                &plan.prepared[0].route,
                PreparedRoute::Q53Hybrid(_)
            ));
            let params = match &plan.prepared[0].route {
                PreparedRoute::Q53Hybrid(prepared) => prepared.params,
                _ => panic!("horizontal-cache fixture remains Q53-admitted"),
            };
            let (q53_frame, q53_report) =
                runtime.dispatch_validated_chain(&frame, plan, &cancelled, Instant::now())?;
            assert_eq!(q53_report.routes.len(), 1);
            assert_eq!(q53_report.routes[0], "q53_hybrid_horizontal_cache");
            assert_eq!(q53_report.effect_passes, 3);
            assert_eq!(q53_report.precision_passes, 1);
            assert_eq!(q53_report.readback_bytes, 4, "status word only");
            assert!(q53_report.completion_waited);
            assert_eq!(q53_report.result_copy_bytes, 0);
            let q53_pixels = q53_frame.readback_image()?.pixels;
            for (pixel, (actual, expected)) in q53_pixels.iter().zip(&expected.pixels).enumerate() {
                for channel in 0..4 {
                    assert_eq!(
                        actual[channel].to_bits(),
                        expected[channel].to_bits(),
                        "Q53 HDR={hdr} depth={depth} pixel={pixel} channel={channel}"
                    );
                }
            }

            // Compare the new materialized-cache shader transaction directly
            // against the unchanged direct Q53 transaction, pixel-for-pixel.
            let uniform = crate::q53_hybrid_runtime::prepare_q53_uniform(params)
                .expect("test descriptor is Q53-admitted");
            let layout = crate::q53_horizontal_cache::prepare_layout(
                params,
                uniform.bytes(),
                &runtime.gpu.device.limits(),
            )
            .expect("small native fixture has a bounded cache layout");
            let direct_output = GpuFrame::upload_image(&source, 32, hdr)?;
            let cached_output = GpuFrame::upload_image(&source, 32, hdr)?;
            let source_context = frame.context();
            let destination_context = cached_output.context();
            let reservation = source_context
                .reserve_transient(
                    layout.reservation_bytes,
                    "Q53 horizontal-cache test dispatch",
                )
                .map_err(|problem| {
                    error(
                        "GPU_EFFECT_ERROR",
                        "q53-test.horizontal-cache",
                        &problem.to_string(),
                    )
                })?;
            let pipeline = runtime
                .q53_pipeline
                .as_ref()
                .expect("Q53 pipelines were created during preflight");
            pipeline
                .dispatch_into(q53_test_dispatch(
                    &frame,
                    &direct_output,
                    &frame.context(),
                    &runtime.gpu.context,
                    params,
                    uniform,
                    &cancelled,
                )?)
                .map_err(|problem| error("GPU_EFFECT_ERROR", "q53-test.direct", &problem))?;
            pipeline
                .dispatch_into_horizontal_cache(
                    crate::q53_hybrid_runtime::HybridDispatch {
                        source: frame.texture(),
                        destination: cached_output.texture(),
                        params,
                        q53_uniform: uniform,
                        source_context: &source_context,
                        destination_context: &destination_context,
                        cancelled: &cancelled,
                        pipeline_lock_held: false,
                        reservation,
                    },
                    layout,
                )
                .map_err(|problem| {
                    error("GPU_EFFECT_ERROR", "q53-test.horizontal-cache", &problem)
                })?;
            assert_q53_test_images_bitwise(
                "horizontal Q53 cache vs direct Q53",
                &cached_output.readback_image()?,
                &direct_output.readback_image()?,
            );

            // The exact Fullwide GPU path remains available as a bitwise
            // control for every Q53-admitted input.
            let _force_fullwide = ForceFullwideRouteGuard::new();
            let wide_plan =
                runtime.resolve_effect_chain(&frame, &effects, hdr, depth, &cancelled, false)?;
            assert!(matches!(
                &wide_plan.prepared[0].route,
                PreparedRoute::FullwideTurbulence(_)
            ));
            let (wide_frame, wide_report) =
                runtime.dispatch_validated_chain(&frame, wide_plan, &cancelled, Instant::now())?;
            assert_eq!(wide_report.routes.len(), 1);
            assert_eq!(wide_report.routes[0], "fullwide_turbulence");
            assert_eq!(wide_report.effect_passes, 1);
            assert_eq!(wide_report.precision_passes, 1);
            assert_eq!(wide_report.readback_bytes, 4);
            let wide_pixels = wide_frame.readback_image()?.pixels;
            assert_eq!(q53_pixels.len(), wide_pixels.len());
            for (pixel, (q53, wide)) in q53_pixels.iter().zip(&wide_pixels).enumerate() {
                for channel in 0..4 {
                    assert_eq!(
                        q53[channel].to_bits(),
                        wide[channel].to_bits(),
                        "Q53/Fullwide HDR={hdr} depth={depth} pixel={pixel} channel={channel}"
                    );
                }
            }
            drop(_force_fullwide);

            let input_after = frame
                .readback_image()?
                .pixels
                .iter()
                .flatten()
                .map(|value| value.to_bits())
                .collect::<Vec<_>>();
            assert_eq!(input_after, input_before, "Q53 preserves immutable input");

            // A legal but nonidentity transform must retain the existing
            // Fullwide GPU route rather than weakening Q53's domain.
            let mut unsupported = effects[0].clone();
            unsupported.params.insert("rotation".into(), 0.25);
            let refused = runtime.resolve_effect_chain(
                &frame,
                std::slice::from_ref(&unsupported),
                hdr,
                depth,
                &cancelled,
                false,
            )?;
            assert!(matches!(
                &refused.prepared[0].route,
                PreparedRoute::FullwideTurbulence(_)
            ));
        }

        let source = host_fusion_test_image(false);
        let frame = GpuFrame::upload_image(&source, 8, false)?;
        let source_pixels_before = frame.readback_image()?.pixels;
        let plan = runtime.resolve_effect_chain(&frame, &effects, false, 8, &cancelled, false)?;
        assert!(matches!(
            &plan.prepared[0].route,
            PreparedRoute::Q53Hybrid(_)
        ));
        let reserved_bytes = runtime.gpu.context.transient_usage()?.0;
        let already_cancelled = || true;
        let cancellation = runtime
            .dispatch_validated_chain(&frame, plan, &already_cancelled, Instant::now())
            .err()
            .expect("pre-submit cancellation must not publish a frame");
        assert_eq!(cancellation.code, "RENDER_SUPERSEDED");
        let after_cancel_bytes = runtime.gpu.context.transient_usage()?.0;
        assert!(
            after_cancel_bytes < reserved_bytes,
            "pre-submit cancellation releases the Q53 reservation"
        );

        let post_submit_plan =
            runtime.resolve_effect_chain(&frame, &effects, false, 8, &cancelled, false)?;
        assert!(matches!(
            &post_submit_plan.prepared[0].route,
            PreparedRoute::Q53Hybrid(_)
        ));
        let cancellation_checks = std::sync::atomic::AtomicUsize::new(0);
        let cancel_after_status =
            || cancellation_checks.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= 4;
        let late_cancel = runtime
            .dispatch_validated_chain(
                &frame,
                post_submit_plan,
                &cancel_after_status,
                Instant::now(),
            )
            .err()
            .expect("post-submit cancellation must refuse output publication");
        assert_eq!(late_cancel.code, "RENDER_SUPERSEDED");
        assert!(
            cancellation_checks.load(std::sync::atomic::Ordering::SeqCst) >= 5,
            "cancellation was observed after Q53 submission/status completion"
        );
        assert_eq!(
            frame.readback_image()?.pixels,
            source_pixels_before,
            "late cancellation leaves the caller's input immutable"
        );
        Ok(())
    }

    #[test]
    #[ignore = "native GPU; checks cache refusal, direct-Q53 correctness, and pre-submit Fullwide selection"]
    fn native_q53_cache_budget_fallback_selects_direct_then_fullwide_before_submit(
    ) -> crate::Result<()> {
        let effects = [q53_identity_effect()];
        let not_cancelled = || false;
        let source = host_fusion_test_image(false);
        let mut expected = source.clone();
        let cpu_effects = fullwide_cpu_reference_effects(&effects);
        crate::effects::try_apply_precision(&mut expected, &cpu_effects, false)
            .expect("independent CPU Turbulence oracle succeeds before GPU registration");
        apply_cpu_precision_for_fullwide_test(&mut expected, 8)?;

        let _packages = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new()?;
        let frame = GpuFrame::upload_image(&source, 8, false)?;
        let initial_plan =
            runtime.resolve_effect_chain(&frame, &effects, false, 8, &not_cancelled, false)?;
        let (params, cache_layout) = match &initial_plan.prepared[0].route {
            PreparedRoute::Q53Hybrid(prepared) => (
                prepared.params,
                prepared
                    .horizontal_layout
                    .expect("unconstrained fixture admits the row cache"),
            ),
            _ => panic!("unconstrained fixture must initially admit Q53"),
        };
        drop(initial_plan);

        let direct_bytes = crate::q53_hybrid_runtime::q53_transient_reservation_bytes(
            params,
            &runtime.gpu.device.limits(),
        )
        .expect("direct Q53 reservation is bounded");
        assert!(cache_layout.reservation_bytes > direct_bytes);
        let (used, limit, _) = runtime.gpu.context.transient_usage()?;
        let available = limit
            .checked_sub(used)
            .expect("transient usage does not exceed its budget");
        assert!(available >= cache_layout.reservation_bytes);
        let cache_blocker_bytes = available - direct_bytes;
        let cache_blocker = runtime
            .gpu
            .context
            .reserve_transient(cache_blocker_bytes, "Q53 test cache-only budget pressure")
            .map_err(|problem| {
                error(
                    "GPU_EFFECT_ERROR",
                    "q53-test.cache-budget",
                    &problem.to_string(),
                )
            })?;
        let direct_plan =
            runtime.resolve_effect_chain(&frame, &effects, false, 8, &not_cancelled, false)?;
        let direct_params = match &direct_plan.prepared[0].route {
            PreparedRoute::Q53Hybrid(prepared) => {
                assert!(prepared.horizontal_layout.is_none());
                assert_eq!(prepared.params, params);
                prepared.params
            }
            _ => panic!("cache-only budget pressure must retain direct Q53"),
        };
        let (direct_frame, direct_report) = runtime.dispatch_validated_chain(
            &frame,
            direct_plan,
            &not_cancelled,
            Instant::now(),
        )?;
        assert_eq!(direct_report.routes.len(), 1);
        assert_eq!(direct_report.routes[0], "q53_hybrid");
        assert_eq!(direct_report.effect_passes, 2);
        assert_eq!(direct_report.precision_passes, 1);
        assert_eq!(direct_report.readback_bytes, 4);
        let direct_pixels = direct_frame.readback_image()?.pixels;
        for (index, (actual, expected)) in direct_pixels.iter().zip(&expected.pixels).enumerate() {
            for channel in 0..4 {
                assert_eq!(
                    actual[channel].to_bits(),
                    expected[channel].to_bits(),
                    "direct-Q53 fallback pixel={index} channel={channel}"
                );
            }
        }
        drop(cache_blocker);

        let (used, limit, _) = runtime.gpu.context.transient_usage()?;
        let available = limit
            .checked_sub(used)
            .expect("transient usage does not exceed its budget");
        let fullwide_blocker = runtime
            .gpu
            .context
            .reserve_transient(available, "Q53 test direct-route budget pressure")
            .map_err(|problem| {
                error(
                    "GPU_EFFECT_ERROR",
                    "q53-test.fullwide-budget",
                    &problem.to_string(),
                )
            })?;
        let fullwide_plan =
            runtime.resolve_effect_chain(&frame, &effects, false, 8, &not_cancelled, false)?;
        assert!(matches!(
            &fullwide_plan.prepared[0].route,
            PreparedRoute::FullwideTurbulence(selected) if *selected == direct_params
        ));
        drop(fullwide_plan);
        drop(fullwide_blocker);
        Ok(())
    }

    #[test]
    #[ignore = "native GPU; checks actual Q53 admission boundaries against the independent CPU and Fullwide GPU paths"]
    fn native_q53_admission_domain_matches_cpu_and_fullwide_raw_pixels() -> crate::Result<()> {
        struct DomainCase {
            label: String,
            effect: Effect,
            source: Image,
            expected: Image,
            depth: u32,
            hdr: bool,
            expect_q53: bool,
        }
        let mut cases = Vec::with_capacity(47);
        let mut add_case = |label: String,
                            amount: f64,
                            scale: f64,
                            seed: f64,
                            speed: f64,
                            time: crate::document::Time,
                            hdr: bool,
                            depth: u32,
                            extra: Option<(&'static str, f64)>,
                            expect_q53: bool|
         -> crate::Result<()> {
            let base = host_fusion_test_image(hdr);
            let source = Image {
                role: base.role,
                width: 67,
                height: 41,
                time,
                pixels: (0..67usize * 41)
                    .map(|index| base.pixels[index % base.pixels.len()])
                    .collect(),
            };
            let mut effect = q53_identity_effect();
            effect.amount = amount;
            effect.params.insert("scale".into(), scale);
            effect.params.insert("seed".into(), seed);
            effect.params.insert("speed".into(), speed);
            if let Some((name, value)) = extra {
                effect.params.insert(name.into(), value);
            }
            let cpu_effects = fullwide_cpu_reference_effects(std::slice::from_ref(&effect));
            let mut expected = source.clone();
            crate::effects::try_apply_precision(&mut expected, &cpu_effects, hdr).expect(
                "independent named CPU Turbulence reference succeeds before GPU registration",
            );
            cases.push(DomainCase {
                label,
                effect,
                source,
                expected,
                depth,
                hdr,
                expect_q53,
            });
            Ok(())
        };

        // The Cartesian core covers both admitted scale endpoints, the next
        // representable value above the lower endpoint, all three important
        // seed values, and amount 0/interior/1. Depth and source alpha/HDR
        // patterns alternate so both declared 8/16-bpc routes see each group.
        let next_scale = f64::from_bits(2.0f64.to_bits() + 1);
        let mut case_index = 0usize;
        for seed in [0.0, 37.0, 65_535.0] {
            for scale in [2.0, next_scale, 70.0, 1_000.0] {
                for amount in [0.0, 0.625, 1.0] {
                    let hdr = case_index % 2 == 1;
                    let depth = if case_index.is_multiple_of(2) { 8 } else { 16 };
                    add_case(
                        format!("core-{case_index}-seed-{seed}-scale-{scale}-amount-{amount}"),
                        amount,
                        scale,
                        seed,
                        0.37,
                        crate::document::Time::new(13, 24)?,
                        hdr,
                        depth,
                        None,
                        true,
                    )?;
                    case_index += 1;
                }
            }
        }

        // Exercise both signs of the near-domain phase through actual rational
        // time × speed preparation, including the legal speed endpoints.
        for (label, time_num, time_den, speed, expect_q53) in [
            ("phase-positive-near-limit", 327_679, 10, 1.0, true),
            ("phase-negative-near-limit", 327_679, 10, -1.0, true),
            ("phase-positive-speed-endpoint", 327_679, 100, 10.0, true),
            ("phase-negative-speed-endpoint", -327_679, 100, 10.0, true),
            ("phase-positive-at-limit-refused", 32_768, 1, 1.0, false),
            ("phase-negative-at-limit-refused", -32_768, 1, 1.0, false),
        ] {
            add_case(
                label.to_owned(),
                0.625,
                1_000.0,
                65_535.0,
                speed,
                crate::document::Time::new(time_num, time_den)?,
                label.contains("negative"),
                if label.contains("speed-endpoint") {
                    16
                } else {
                    8
                },
                None,
                expect_q53,
            )?;
        }

        // These are valid Fullwide inputs outside Q53's identity/default-
        // fractal guard. The production planner must refuse Q53 and preserve
        // the exact Fullwide route.
        for (label, parameter, value) in [
            ("offset-refusal", "offset_x", 0.25),
            ("rotation-refusal", "rotation", 1.0),
            ("persistence-refusal", "persistence", 0.75),
            ("octaves-three-refusal", "octaves", 3.0),
            ("octaves-five-refusal", "octaves", 5.0),
        ] {
            add_case(
                label.to_owned(),
                0.625,
                70.0,
                37.0,
                0.37,
                crate::document::Time::new(13, 24)?,
                true,
                16,
                Some((parameter, value)),
                false,
            )?;
        }

        assert_eq!(
            cases.len(),
            47,
            "keep this admission matrix bounded and explicit"
        );
        let _packages = enable_fusion_packages_for_test();
        let not_cancelled = || false;
        let mut runtime = Runtime::new()?;
        let runtime_context = runtime.gpu.context.clone();
        if runtime.fullwide_pipeline.is_none() {
            runtime.fullwide_pipeline = Some(
                crate::fullwide_gpu_runtime::Pipeline::new(runtime_context.clone()).map_err(
                    |problem| error("GPU_EFFECT_SHADER_INVALID", "q53-domain.fullwide", &problem),
                )?,
            );
        }

        for case in cases {
            let input = GpuFrame::upload_image(&case.source, case.depth as u8, case.hdr)?;
            let input_context = input.context();
            let input_before = input
                .readback_image()?
                .pixels
                .iter()
                .flatten()
                .map(|value| value.to_bits())
                .collect::<Vec<_>>();
            let plan = runtime.resolve_effect_chain(
                &input,
                std::slice::from_ref(&case.effect),
                case.hdr,
                case.depth,
                &not_cancelled,
                false,
            )?;
            assert_eq!(plan.prepared.len(), 1, "{}", case.label);
            let (params, q53_uniform) = match &plan.prepared[0].route {
                PreparedRoute::Q53Hybrid(prepared) => {
                    assert!(
                        case.expect_q53,
                        "{} was unexpectedly Q53-admitted",
                        case.label
                    );
                    (prepared.params, Some(prepared.uniform))
                }
                PreparedRoute::FullwideTurbulence(params) => {
                    assert!(!case.expect_q53, "{} unexpectedly fell back", case.label);
                    (*params, None)
                }
                PreparedRoute::Package => panic!("{} selected an ordinary package", case.label),
            };
            drop(plan); // release the production preflight reservation before direct raw dispatch

            let wide_target = GpuFrame::upload_image(&case.source, 32, case.hdr)?;
            runtime
                .fullwide_pipeline
                .as_ref()
                .expect("Fullwide comparison pipeline was initialized")
                .dispatch_into(crate::fullwide_gpu_runtime::Dispatch {
                    source: input.texture(),
                    destination: wide_target.texture(),
                    source_context: &input_context,
                    destination_context: &runtime_context,
                    params,
                    cancelled: &not_cancelled,
                    pipeline_lock_held: false,
                })
                .map_err(|problem| error("GPU_EFFECT_ERROR", "q53-domain.fullwide", &problem))?;
            let wide_pixels = wide_target.readback_image()?.pixels;
            let expected_pixels = &case.expected.pixels;
            assert_eq!(wide_pixels.len(), expected_pixels.len(), "{}", case.label);
            for (pixel, (actual, expected)) in wide_pixels.iter().zip(expected_pixels).enumerate() {
                for channel in 0..4 {
                    assert_eq!(
                        actual[channel].to_bits(),
                        expected[channel].to_bits(),
                        "{} Fullwide vs CPU pixel={pixel} channel={channel} HDR={}",
                        case.label,
                        case.hdr
                    );
                }
            }

            if let Some(q53_uniform) = q53_uniform {
                let q53_target = GpuFrame::upload_image(&case.source, 32, case.hdr)?;
                runtime
                    .q53_pipeline
                    .as_ref()
                    .expect("production route preflight built Q53 pipeline")
                    .dispatch_into(q53_test_dispatch(
                        &input,
                        &q53_target,
                        &input_context,
                        &runtime_context,
                        params,
                        q53_uniform,
                        &not_cancelled,
                    )?)
                    .map_err(|problem| error("GPU_EFFECT_ERROR", "q53-domain.hybrid", &problem))?;
                let q53_pixels = q53_target.readback_image()?.pixels;
                assert_eq!(q53_pixels.len(), wide_pixels.len(), "{}", case.label);
                for (pixel, (actual, expected)) in q53_pixels.iter().zip(&wide_pixels).enumerate() {
                    for channel in 0..4 {
                        assert_eq!(
                            actual[channel].to_bits(),
                            expected[channel].to_bits(),
                            "{} Q53 vs Fullwide pixel={pixel} channel={channel} HDR={}",
                            case.label,
                            case.hdr
                        );
                    }
                }
                for (pixel, (actual, expected)) in
                    q53_pixels.iter().zip(expected_pixels).enumerate()
                {
                    for channel in 0..4 {
                        assert_eq!(
                            actual[channel].to_bits(),
                            expected[channel].to_bits(),
                            "{} Q53 vs CPU pixel={pixel} channel={channel} HDR={}",
                            case.label,
                            case.hdr
                        );
                    }
                }
            }

            let input_after = input
                .readback_image()?
                .pixels
                .iter()
                .flatten()
                .map(|value| value.to_bits())
                .collect::<Vec<_>>();
            assert_eq!(
                input_after, input_before,
                "{} input was mutated",
                case.label
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "native GPU; full-frame 8/16-bpc HD/UHD Q53 ordering, CPU parity, and Fullwide control"]
    fn native_q53_hd_uhd_prefix_and_hue_suffix_match_cpu_and_fullwide() -> crate::Result<()> {
        // Each CPU oracle is constructed before external packages are enabled.
        // The CPU Turbulence control changes only that effect's kind so Hue and
        // Contrast retain their own reference implementations and parameters.
        let specifications = [
            ("HD-8-SDR", 1920u32, 1080u32, 8u32, false),
            ("HD-16-HDR", 1920, 1080, 16, true),
            ("UHD-8-HDR", 3840, 2160, 8, true),
            ("UHD-16-SDR", 3840, 2160, 16, false),
        ];
        let time = crate::document::Time::new(13, 24)?;
        let mut cases = Vec::with_capacity(specifications.len());
        for (label, width, height, depth, hdr) in specifications {
            let base = host_fusion_test_image(hdr);
            let source = Image {
                role: base.role,
                width,
                height,
                time,
                pixels: (0..(width as usize * height as usize))
                    .map(|index| base.pixels[index % base.pixels.len()])
                    .collect(),
            };
            let mut prefix = crate::effects::default_effect("contrast");
            prefix.amount = 0.375;
            let turbulence = q53_identity_effect();
            let mut hue = crate::effects::default_effect("hue");
            hue.amount = 16.0;
            let effects = vec![prefix, turbulence.clone(), hue];
            let mut expected = source.clone();
            crate::effects::try_apply_precision(
                &mut expected,
                std::slice::from_ref(&effects[0]),
                hdr,
            )
            .expect("independent CPU prefix succeeds");
            apply_cpu_precision_for_fullwide_test(&mut expected, depth)?;
            let mut cpu_turbulence = turbulence;
            cpu_turbulence.kind = "turbulence_noise".into();
            crate::effects::try_apply_precision(
                &mut expected,
                std::slice::from_ref(&cpu_turbulence),
                hdr,
            )
            .expect("independent legacy CPU Turbulence succeeds");
            apply_cpu_precision_for_fullwide_test(&mut expected, depth)?;
            crate::effects::try_apply_precision(
                &mut expected,
                std::slice::from_ref(&effects[2]),
                hdr,
            )
            .expect("independent CPU Hue suffix succeeds");
            apply_cpu_precision_for_fullwide_test(&mut expected, depth)?;
            cases.push((label, depth, hdr, source, effects, expected));
        }

        let _packages = enable_ordered_test_packages();
        let mut runtime = Runtime::new()?;
        let not_cancelled = || false;
        for (label, depth, hdr, source, effects, expected) in cases {
            let frame = GpuFrame::upload_image(&source, depth as u8, hdr)?;
            let input_before = frame.readback_image()?.pixels;
            let plan = runtime.resolve_effect_chain(
                &frame,
                &effects,
                hdr,
                depth,
                &not_cancelled,
                false,
            )?;
            assert_eq!(plan.prepared.len(), 3, "{label}");
            assert!(
                matches!(&plan.prepared[1].route, PreparedRoute::Q53Hybrid(_)),
                "{label}"
            );
            let (q53_frame, q53_report) =
                runtime.dispatch_validated_chain(&frame, plan, &not_cancelled, Instant::now())?;
            assert_eq!(q53_report.routes.len(), 3, "{label}");
            assert_eq!(
                q53_report.routes[1], "q53_hybrid_horizontal_cache",
                "{label}"
            );
            assert_eq!(
                q53_report.effect_passes, 5,
                "prefix + 3 cached Q53 passes + Hue ({label})"
            );
            assert_eq!(
                q53_report.precision_passes, 3,
                "one precision boundary per effect ({label})"
            );
            assert_eq!(q53_report.readback_bytes, 4, "status word only ({label})");
            assert_eq!(q53_report.result_copy_bytes, 0, "{label}");
            assert!(q53_report.completion_waited, "{label}");
            let q53_pixels = q53_frame.readback_image()?.pixels;
            assert_eq!(q53_pixels.len(), expected.pixels.len(), "{label}");
            for (pixel, (actual, expected)) in q53_pixels.iter().zip(&expected.pixels).enumerate() {
                for channel in 0..4 {
                    assert_eq!(
                        actual[channel].to_bits(),
                        expected[channel].to_bits(),
                        "Q53 ordered CPU parity {label} pixel={pixel} channel={channel}"
                    );
                }
            }

            let _force_fullwide = ForceFullwideRouteGuard::new();
            let wide_plan = runtime.resolve_effect_chain(
                &frame,
                &effects,
                hdr,
                depth,
                &not_cancelled,
                false,
            )?;
            assert!(
                matches!(
                    &wide_plan.prepared[1].route,
                    PreparedRoute::FullwideTurbulence(_)
                ),
                "{label}"
            );
            let (wide_frame, wide_report) = runtime.dispatch_validated_chain(
                &frame,
                wide_plan,
                &not_cancelled,
                Instant::now(),
            )?;
            assert_eq!(wide_report.routes[1], "fullwide_turbulence", "{label}");
            let wide_pixels = wide_frame.readback_image()?.pixels;
            assert_eq!(q53_pixels.len(), wide_pixels.len(), "{label}");
            for (pixel, (q53, wide)) in q53_pixels.iter().zip(&wide_pixels).enumerate() {
                for channel in 0..4 {
                    assert_eq!(
                        q53[channel].to_bits(),
                        wide[channel].to_bits(),
                        "Q53/Fullwide ordered parity {label} pixel={pixel} channel={channel}"
                    );
                }
            }
            assert_eq!(
                frame.readback_image()?.pixels,
                input_before,
                "{label}: input immutable"
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU backend; checks all-pixel CPU parity for Q34 one through four octaves"]
    fn native_q34_one_to_four_octaves_fullframe_cpu_parity() -> crate::Result<()> {
        let mut cases = Vec::new();
        for hdr in [false, true] {
            for octaves in 1..=4 {
                let source = host_fusion_test_image(hdr);
                let effect = host_fusion_effects(50_000.0, 0.625, f64::from(octaves), 2.0)
                    .into_iter()
                    .next()
                    .expect("Turbulence fixture");
                let mut expected = source.clone();
                let cpu_effects = fullwide_cpu_reference_effects(std::slice::from_ref(&effect));
                crate::effects::try_apply_precision(&mut expected, &cpu_effects, hdr)
                    .expect("independent CPU reference succeeds");
                assert_fullwide_cpu_reference_changed(&source, &expected);
                cases.push((hdr, octaves, source, effect, expected));
            }
        }
        let _packages = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new()?;
        let not_cancelled = || false;
        for (hdr, octaves, source, effect, expected) in cases {
            let frame = GpuFrame::upload_image(&source, 32, hdr)?;
            let plan = runtime.resolve_effect_chain(
                &frame,
                std::slice::from_ref(&effect),
                hdr,
                32,
                &not_cancelled,
                false,
            )?;
            assert!(
                plan.prepared[0].fusion_fixed_q34_turbulence,
                "HDR={hdr} octaves={octaves}"
            );
            assert!(plan.prepared[0].prepare_extent.is_none());
            let (output, report) =
                runtime.dispatch_validated_chain(&frame, plan, &not_cancelled, Instant::now())?;
            assert_eq!(report.effect_passes, 1, "HDR={hdr} octaves={octaves}");
            assert_eq!(report.precision_passes, 0, "HDR={hdr} octaves={octaves}");
            let actual = output.readback_image()?;
            for (pixel, (got, want)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
                for channel in 0..4 {
                    assert!(
                        (got[channel] - want[channel]).abs() <= 2.0e-6,
                        "HDR={hdr} octaves={octaves} pixel={pixel} channel={channel}: {} != {}",
                        got[channel],
                        want[channel]
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU backend; full-frame 50k-offset Q34 HD/UHD outputs must meet independent CPU 2e-6 gate"]
    fn native_q34_four_octaves_50k_offset_hd_uhd_fullframe_cpu_parity() -> crate::Result<()> {
        let effect = host_fusion_effects(50_000.0, 0.625, 4.0, 2.0)
            .into_iter()
            .next()
            .expect("Turbulence fixture");
        let mut cases = Vec::new();
        for hdr in [false, true] {
            for (label, width, height) in [("HD", 1920u32, 1080u32), ("UHD", 3840, 2160)] {
                let mut source = host_fusion_test_image(hdr);
                let tile = source.pixels.clone();
                source.width = width;
                source.height = height;
                source.pixels = (0..width as usize * height as usize)
                    .map(|index| tile[index % tile.len()])
                    .collect();
                let mut expected = source.clone();
                let cpu_effects = fullwide_cpu_reference_effects(std::slice::from_ref(&effect));
                crate::effects::try_apply_precision(&mut expected, &cpu_effects, hdr)
                    .expect("independent CPU reference succeeds");
                assert_fullwide_cpu_reference_changed(&source, &expected);
                cases.push((hdr, label, source, expected));
            }
        }
        let _packages = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new()?;
        let not_cancelled = || false;
        for (hdr, label, source, expected) in cases {
            let frame = GpuFrame::upload_image(&source, 32, hdr)?;
            let plan = runtime.resolve_effect_chain(
                &frame,
                std::slice::from_ref(&effect),
                hdr,
                32,
                &not_cancelled,
                false,
            )?;
            assert!(
                plan.prepared[0].fusion_fixed_q34_turbulence,
                "{label} HDR={hdr}"
            );
            assert!(
                plan.prepared[0].prepare_extent.is_none(),
                "{label} HDR={hdr}"
            );
            let (output, report) =
                runtime.dispatch_validated_chain(&frame, plan, &not_cancelled, Instant::now())?;
            assert_eq!(report.effect_passes, 1, "{label} HDR={hdr}");
            assert_eq!(report.precision_passes, 0, "{label} HDR={hdr}");
            let actual = output.readback_image()?;
            let mut max_abs = 0.0f32;
            let mut over_2e6 = 0usize;
            let mut channels = 0usize;
            for (got, want) in actual
                .pixels
                .iter()
                .flatten()
                .zip(expected.pixels.iter().flatten())
            {
                let delta = (got - want).abs();
                max_abs = max_abs.max(delta);
                over_2e6 += usize::from(delta > 2.0e-6);
                channels += 1;
            }
            eprintln!(
                "Q34_50K_FULLFRAME label={label} HDR={hdr} max_abs={max_abs} channels_over_2e-6={over_2e6}/{channels}"
            );
            assert_eq!(
                over_2e6, 0,
                "{label} HDR={hdr} full-frame output exceeds 2e-6"
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU backend; default UHD four-octave Turbulence retains Main's two-pass cache route"]
    fn native_default_uhd_four_octave_cache_direct_and_q34_cpu_diagnostic() {
        let width = 3840;
        let height = 2160;
        let source = Image {
            role: crate::render::ImageRole::Color,
            width,
            height,
            time: crate::document::Time::new(7, 24).expect("fixture time"),
            pixels: vec![[0.25, 0.125, 0.0625, 1.0]; width as usize * height as usize],
        };
        let effect = crate::effects::default_effect(TURBULENCE_NOISE_ID);
        let mut expected = source.clone();
        let cpu_effects = fullwide_cpu_reference_effects(std::slice::from_ref(&effect));
        crate::effects::try_apply_precision(&mut expected, &cpu_effects, false)
            .expect("independent CPU turbulence reference succeeds");
        assert_fullwide_cpu_reference_changed(&source, &expected);
        let _packages = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new().expect("native GPU runtime");
        let frame = GpuFrame::upload_image(&source, 32, false).expect("upload default UHD fixture");
        let not_cancelled = || false;
        let (cached_report, cached) = {
            let _cache_route = ForceTurbulenceCacheRouteGuard::new();
            let cached_plan = runtime
                .resolve_effect_chain(
                    &frame,
                    std::slice::from_ref(&effect),
                    false,
                    32,
                    &not_cancelled,
                    false,
                )
                .expect("default cache route preflight");
            assert!(cached_plan.prepared[0].prepare_extent.is_some());
            assert!(!matches!(
                &cached_plan.prepared[0].route,
                PreparedRoute::FullwideTurbulence(_)
            ));
            let (cached_output, cached_report) = runtime
                .dispatch_validated_chain(&frame, cached_plan, &not_cancelled, Instant::now())
                .expect("default UHD cache dispatch");
            assert_eq!(cached_report.effect_passes, 2);
            assert_eq!(cached_report.precision_passes, 0);
            assert_eq!(cached_report.result_copy_bytes, 0);
            (
                cached_report,
                cached_output.readback_image().expect("read cached output"),
            )
        };

        let (direct_report, direct) = {
            let _fullwide_route = ForceFullwideRouteGuard::new();
            let direct_plan = runtime
                .resolve_effect_chain(
                    &frame,
                    std::slice::from_ref(&effect),
                    false,
                    32,
                    &not_cancelled,
                    false,
                )
                .expect("direct Fullwide diagnostic preflight");
            assert!(matches!(
                direct_plan.prepared[0].route,
                PreparedRoute::FullwideTurbulence(_)
            ));
            let (direct_output, report) = runtime
                .dispatch_validated_chain(&frame, direct_plan, &not_cancelled, Instant::now())
                .expect("direct Fullwide diagnostic dispatch");
            (
                report,
                direct_output.readback_image().expect("read direct output"),
            )
        };
        let (q34_report, q34) = {
            let q34_plan = runtime
                .resolve_effect_chain(
                    &frame,
                    std::slice::from_ref(&effect),
                    false,
                    32,
                    &not_cancelled,
                    false,
                )
                .expect("default UHD low-octave Q34 preflight");
            assert!(q34_plan.prepared[0].fusion_fixed_q34_turbulence);
            assert!(q34_plan.prepared[0].prepare_extent.is_none());
            let (output, report) = runtime
                .dispatch_validated_chain(&frame, q34_plan, &not_cancelled, Instant::now())
                .expect("default UHD Q34 dispatch");
            (report, output.readback_image().expect("read Q34 output"))
        };
        assert_eq!(q34_report.effect_passes, 1);
        assert_eq!(q34_report.precision_passes, 0);
        assert_eq!(q34_report.result_copy_bytes, 0);
        let stats = |actual: &Image| {
            let mut max_abs = 0.0f32;
            let mut over_2e6 = 0usize;
            let mut channels = 0usize;
            for (got, want) in actual
                .pixels
                .iter()
                .flatten()
                .zip(expected.pixels.iter().flatten())
            {
                let delta = (got - want).abs();
                max_abs = max_abs.max(delta);
                over_2e6 += usize::from(delta > 2.0e-6);
                channels += 1;
            }
            (max_abs, over_2e6, channels)
        };
        let cached_stats = stats(&cached);
        let direct_stats = stats(&direct);
        let q34_stats = stats(&q34);
        eprintln!(
            "TURBULENCE_Q34_ORACLE_GATE width={width} height={height} q34_max_abs={} q34_channels_over_2e-6={}/{}",
            q34_stats.0, q34_stats.1, q34_stats.2
        );
        assert_eq!(
            q34_stats.1, 0,
            "default UHD Q34 must meet 2e-6 on every channel"
        );
        eprintln!(
            "TURBULENCE_CACHE_ORACLE_DIAGNOSTIC width={width} height={height} time=7/24 cache_route=existing-main-two-pass cache_effect_passes={} cached_max_abs={} cached_channels_over_2e-6={}/{} direct_route=FullwideTurbulence direct_status_bytes={} direct_max_abs={} direct_channels_over_2e-6={}/{} q34_route=FixedQ30_34 q34_max_abs={} q34_channels_over_2e-6={}/{} tolerance=2e-6 oracle=independent-legacy-turbulence-plus-main-precision",
            cached_report.effect_passes,
            cached_stats.0,
            cached_stats.1,
            cached_stats.2,
            direct_report.readback_bytes,
            direct_stats.0,
            direct_stats.1,
            direct_stats.2,
            q34_stats.0,
            q34_stats.1,
            q34_stats.2,
        );
    }

    #[test]
    #[ignore = "native GPU regression; compare natural 8-octave route and forced Fullwide control against unchanged CPU f64 oracle"]
    fn native_recovery_8_octave_fullwide_matches_independent_cpu_at_fixed_uhd_probes(
    ) -> crate::Result<()> {
        const WIDTH: u32 = 3840;
        const HEIGHT: u32 = 2160;
        let time = crate::document::Time::new(45, 24)?;
        const GATE: f32 = 2.0e-6;
        const PROBES: [(u32, u32); 13] = [
            (1, 0),
            (2881, 1620),
            (0, 0),
            (3839, 0),
            (0, 2159),
            (3839, 2159),
            (1919, 1079),
            (1920, 1080),
            (1920, 0),
            (0, 1080),
            (3839, 1080),
            (1920, 2159),
            (1000, 777),
        ];

        let mut base = host_fusion_test_image(true);
        let tile = base.pixels.clone();
        base.width = WIDTH;
        base.height = HEIGHT;
        base.time = time;
        base.pixels = (0..WIDTH as usize * HEIGHT as usize)
            .map(|index| tile[index % tile.len()])
            .collect();
        let wide_effect = host_recovery_fusion_effects(0.73)
            .into_iter()
            .next()
            .expect("recovery fixture starts with Turbulence");
        assert_eq!(wide_effect.params.get("octaves"), Some(&8.0));
        let mut control_effect = wide_effect.clone();
        control_effect.params.insert("octaves".into(), 4.0);

        // Construct independent named CPU references before external GPU packages
        // are enabled; both cases use the existing f64 effects oracle unchanged.
        let mut cases = Vec::with_capacity(2);
        for (label, effect) in [
            ("recovery-8-octave", wide_effect),
            ("recovery-4-octave-control", control_effect),
        ] {
            let mut expected = base.clone();
            let cpu_effect = fullwide_cpu_reference_effects(std::slice::from_ref(&effect));
            crate::effects::try_apply_precision(&mut expected, &cpu_effect, true)
                .expect("unchanged independent CPU f64 turbulence oracle succeeds");
            assert_fullwide_cpu_reference_changed(&base, &expected);
            let expected_probes =
                PROBES.map(|(x, y)| expected.pixels[y as usize * WIDTH as usize + x as usize]);
            cases.push((label, effect, expected_probes));
        }

        // Prepare the negative-phase CPU oracle before enabling external GPU
        // packages, just like the two UHD references above.
        let negative_time = crate::document::Time::new(13, 24)?;
        let mut negative_base = host_fusion_test_image(true);
        let negative_tile = negative_base.pixels.clone();
        negative_base.width = 64;
        negative_base.height = 36;
        negative_base.time = negative_time;
        negative_base.pixels = (0..64usize * 36)
            .map(|index| negative_tile[index % negative_tile.len()])
            .collect();
        let negative_effect = host_fusion_effects(50_000.0, 0.625, 8.0, 2.0)
            .into_iter()
            .next()
            .expect("existing affine fixture starts with Turbulence");
        let mut negative_expected = negative_base.clone();
        let negative_cpu = fullwide_cpu_reference_effects(std::slice::from_ref(&negative_effect));
        crate::effects::try_apply_precision(&mut negative_expected, &negative_cpu, true)
            .expect("unchanged independent CPU oracle accepts negative-phase control");
        assert_fullwide_cpu_reference_changed(&negative_base, &negative_expected);

        let _packages = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new()?;
        let not_cancelled = || false;
        let mut all_failures = Vec::new();
        // Existing large-offset, negative-phase control: at 13/24 seconds the
        // current 0.2 speed plus -0.3 phase remains negative. Its reference was
        // computed above, before external GPU packages were enabled.
        let negative_frame = GpuFrame::upload_image(&negative_base, 32, true)?;
        let negative_plan = runtime.resolve_effect_chain(
            &negative_frame,
            std::slice::from_ref(&negative_effect),
            true,
            32,
            &not_cancelled,
            false,
        )?;
        let negative_fixed_q34 = negative_plan.prepared[0].fusion_fixed_q34_turbulence;
        let negative_route = if negative_fixed_q34 {
            "fixed_q30_34"
        } else {
            match &negative_plan.prepared[0].route {
                PreparedRoute::Package => "gpu_package",
                PreparedRoute::FullwideTurbulence(_) => "fullwide_turbulence",
                PreparedRoute::Q53Hybrid(_) => "q53_hybrid",
            }
        };
        let (negative_output, negative_report) = runtime.dispatch_validated_chain(
            &negative_frame,
            negative_plan,
            &not_cancelled,
            Instant::now(),
        )?;
        assert_eq!(negative_report.effect_passes, 1);
        let negative_expected_status_bytes =
            if matches!(negative_route, "fullwide_turbulence" | "q53_hybrid") {
                4
            } else {
                0
            };
        assert_eq!(
            negative_report.readback_bytes, negative_expected_status_bytes,
            "status readback bytes follow the naturally selected route"
        );
        assert_eq!(negative_report.result_copy_bytes, 0);
        let negative_actual = negative_output.readback_image()?;
        let mut negative_max_abs = 0.0f32;
        let mut negative_failures = Vec::new();
        for (index, (got_pixel, want_pixel)) in negative_actual
            .pixels
            .iter()
            .zip(&negative_expected.pixels)
            .enumerate()
        {
            for channel in 0..4 {
                let error = (got_pixel[channel] - want_pixel[channel]).abs();
                negative_max_abs = negative_max_abs.max(error);
                if !got_pixel[channel].is_finite()
                    || !want_pixel[channel].is_finite()
                    || error > GATE
                {
                    negative_failures.push((
                        index,
                        channel,
                        got_pixel[channel],
                        want_pixel[channel],
                        error,
                    ));
                }
            }
        }
        let negative_completion_waited = negative_report.completion_waited;
        eprintln!(
            "FULLWIDE_NEGATIVE_PHASE_CONTROL {{\"time\":\"13/24\",\"phase\":-0.3,\"speed\":0.2,\"scale\":2.0,\"offset_x\":50000.0,\"offset_y\":-7.0,\"rotation_degrees\":13.0,\"octaves\":8,\"width\":64,\"height\":36,\"max_abs\":{negative_max_abs},\"gate\":{GATE},\"failed_channels\":{},\"route\":\"{negative_route}\",\"fixed_q30_34\":{negative_fixed_q34},\"completion_waited\":{negative_completion_waited},\"oracle_independent_cpu_precomputed_before_gpu_registry\":true,\"route_forced\":false}}",
            negative_failures.len()
        );
        if !negative_failures.is_empty() {
            all_failures.push(format!(
                "negative-phase control: {} failing channels (first: {:?})",
                negative_failures.len(),
                negative_failures.first()
            ));
        }

        for (label, effect, expected_probes) in cases {
            // The 8-octave case records the planner's natural route. Force
            // Fullwide only for the 4-octave comparison control.
            let force_fullwide = label == "recovery-4-octave-control";
            let _force_fullwide = force_fullwide.then(ForceFullwideRouteGuard::new);
            let frame = GpuFrame::upload_image(&base, 32, true)?;
            let input_before = frame.readback_image()?.pixels;
            let plan = runtime.resolve_effect_chain(
                &frame,
                std::slice::from_ref(&effect),
                true,
                32,
                &not_cancelled,
                false,
            )?;
            if force_fullwide {
                assert!(
                    matches!(
                        &plan.prepared[0].route,
                        PreparedRoute::FullwideTurbulence(_)
                    ),
                    "{label}: forced comparison must execute Fullwide"
                );
            }
            let fixed_q34 = plan.prepared[0].fusion_fixed_q34_turbulence;
            let route = if fixed_q34 {
                "fixed_q30_34"
            } else {
                match &plan.prepared[0].route {
                    PreparedRoute::Package => "gpu_package",
                    PreparedRoute::FullwideTurbulence(_) => "fullwide_turbulence",
                    PreparedRoute::Q53Hybrid(_) => "q53_hybrid",
                }
            };
            let (output, report) =
                runtime.dispatch_validated_chain(&frame, plan, &not_cancelled, Instant::now())?;
            assert_eq!(report.effect_passes, 1, "{label}");
            assert_eq!(report.precision_passes, 0, "32-bpc {label}");
            let expected_status_bytes = if matches!(route, "fullwide_turbulence" | "q53_hybrid") {
                4
            } else {
                0
            };
            assert_eq!(
                report.readback_bytes, expected_status_bytes,
                "status bytes follow selected route: {label}"
            );
            assert_eq!(report.result_copy_bytes, 0, "{label}");
            if force_fullwide {
                assert!(
                    report.completion_waited,
                    "forced Fullwide status fence: {label}"
                );
            }
            let completion_waited = report.completion_waited;
            let actual = output.readback_image()?;
            let mut max_abs = 0.0f32;
            let mut failures = Vec::new();
            for (probe_index, (x, y)) in PROBES.into_iter().enumerate() {
                let index = y as usize * WIDTH as usize + x as usize;
                for (channel, want) in expected_probes[probe_index].iter().copied().enumerate() {
                    let got = actual.pixels[index][channel];
                    let error = (got - want).abs();
                    max_abs = max_abs.max(error);
                    if !got.is_finite() || !want.is_finite() || error > GATE {
                        failures.push((x, y, channel, got, want, error));
                    }
                }
            }
            let failures_json =
                serde_json::to_string(&failures).expect("serialize bounded fixed-probe failures");
            eprintln!(
                "FULLWIDE_RECOVERY_PROBES {{\"case\":\"{label}\",\"time\":\"45/24 normalized to 15/8\",\"octaves\":{},\"width\":{WIDTH},\"height\":{HEIGHT},\"hdr\":true,\"depth_bpc\":32,\"probes\":{},\"max_abs\":{max_abs},\"gate\":{GATE},\"failures\":{failures_json},\"route\":\"{route}\",\"fixed_q30_34\":{fixed_q34},\"route_forced\":{force_fullwide},\"effect_passes\":{},\"status_readback_bytes\":{},\"completion_waited\":{completion_waited},\"result_copy_bytes\":{},\"source_immutable\":true}}",
                effect.params["octaves"],
                PROBES.len(),
                report.effect_passes,
                report.readback_bytes,
                report.result_copy_bytes
            );
            if !failures.is_empty() {
                all_failures.push(format!("{label}: {failures_json}"));
            }
            assert_eq!(
                frame.readback_image()?.pixels,
                input_before,
                "{label} input immutable"
            );
        }

        assert!(
            all_failures.is_empty(),
            "unchanged {GATE} independent CPU gate failed after all three cases: {all_failures:#?}"
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU backend; checks default UHD 8/16-bpc Fullwide against full-frame independent CPU precision output"]
    fn native_default_uhd_8_16_fullwide_matches_independent_cpu() -> crate::Result<()> {
        let width = 3840;
        let height = 2160;
        let effect = crate::effects::default_effect(TURBULENCE_NOISE_ID);
        let mut cases = Vec::new();
        for hdr in [false, true] {
            for depth in [8u32, 16] {
                let mut source = host_fusion_test_image(hdr);
                let tile = source.pixels.clone();
                source.width = width;
                source.height = height;
                source.pixels = (0..width as usize * height as usize)
                    .map(|index| tile[index % tile.len()])
                    .collect();
                let mut expected = source.clone();
                let cpu_effects = fullwide_cpu_reference_effects(std::slice::from_ref(&effect));
                crate::effects::try_apply_precision(&mut expected, &cpu_effects, hdr)
                    .expect("independent CPU reference succeeds");
                assert_fullwide_cpu_reference_changed(&source, &expected);
                apply_cpu_precision_for_fullwide_test(&mut expected, depth)?;
                cases.push((hdr, depth, source, expected));
            }
        }
        let _packages = enable_fusion_packages_for_test();
        let _fullwide_route = ForceFullwideRouteGuard::new();
        let mut runtime = Runtime::new()?;
        let not_cancelled = || false;
        for (hdr, depth, source, expected) in cases {
            let frame = GpuFrame::upload_image(&source, depth as u8, hdr)?;
            let plan = runtime.resolve_effect_chain(
                &frame,
                std::slice::from_ref(&effect),
                hdr,
                depth,
                &not_cancelled,
                false,
            )?;
            assert!(matches!(
                plan.prepared[0].route,
                PreparedRoute::FullwideTurbulence(_)
            ));
            let (output, report) =
                runtime.dispatch_validated_chain(&frame, plan, &not_cancelled, Instant::now())?;
            assert_eq!(report.effect_passes, 1, "depth={depth} HDR={hdr}");
            assert_eq!(report.precision_passes, 1, "depth={depth} HDR={hdr}");
            let actual = output.readback_image()?;
            let mut max_abs = 0.0f32;
            let mut over_2e6 = 0usize;
            let mut bit_mismatches = 0usize;
            let mut channels = 0usize;
            for (got, want) in actual
                .pixels
                .iter()
                .flatten()
                .zip(expected.pixels.iter().flatten())
            {
                let delta = (got - want).abs();
                max_abs = max_abs.max(delta);
                over_2e6 += usize::from(delta > 2.0e-6);
                bit_mismatches += usize::from(got.to_bits() != want.to_bits());
                channels += 1;
            }
            eprintln!(
                "FULLWIDE_UHD_PRECISION_ORACLE depth={depth} HDR={hdr} max_abs={max_abs} channels_over_2e-6={over_2e6}/{channels} bit_mismatches={bit_mismatches}/{channels}"
            );
            assert_eq!(
                over_2e6, 0,
                "depth={depth} HDR={hdr} full-frame output exceeds 2e-6"
            );
            assert_eq!(
                bit_mismatches, 0,
                "depth={depth} HDR={hdr} quantized output differs from CPU bitwise"
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU backend; exercises typed Fullwide admission and chain boundaries"]
    fn native_fullwide_route_is_typed_cache_ineligible_and_preserves_time_and_depth_boundaries() {
        let _fullwide_route = ForceFullwideRouteGuard::new();
        let _packages = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new().expect("native GPU runtime");
        let turbulence = host_fusion_effects(50_000.0, 0.625, 4.0, 2.0)
            .into_iter()
            .next()
            .unwrap();
        let levels = crate::effects::default_effect(plugin_api::BUILTIN_LEVELS_ID);
        let chain_shapes = [
            vec![turbulence.clone()],
            vec![levels.clone(), turbulence.clone(), levels.clone()],
            vec![levels.clone(), turbulence.clone()],
        ];
        let cancelled = || false;
        for depth in [8, 16, 32] {
            let frame =
                GpuFrame::upload_image(&host_fusion_test_image(false), depth as u8, false).unwrap();
            for (shape_index, effects) in chain_shapes.iter().enumerate() {
                let plan = runtime
                    .resolve_effect_chain(&frame, effects, false, depth, &cancelled, true)
                    .expect("fullwide chain preflight");
                let turbulence_index = if shape_index == 0 { 0 } else { 1 };
                let PreparedRoute::FullwideTurbulence(params) =
                    &plan.prepared[turbulence_index].route
                else {
                    panic!("explicit Fullwide-route test override must select Fullwide")
                };
                assert!(plan.cache_effects().is_none());
                assert!(plan.prepared[turbulence_index]
                    .cache_uniform_words
                    .is_none());
                assert!(plan.physical_fusions.is_empty());
                assert_eq!(plan.time, frame.time());
                let time = frame.time();
                let expected_phase = (time.num as f64 / time.den as f64) * 0.2;
                let actual_phase =
                    u64::from(params.values[1][0]) | (u64::from(params.values[1][1]) << 32);
                assert_eq!(actual_phase, expected_phase.to_bits());
                let effect_count = effects.len() as u32;
                let (_, report) = runtime
                    .dispatch_validated_chain(&frame, plan, &cancelled, Instant::now())
                    .expect("Fullwide first/middle/last chain dispatch");
                assert_eq!(report.effect_passes, effect_count);
                assert_eq!(
                    report.precision_passes,
                    if depth == 32 { 0 } else { effect_count },
                    "only 8/16-bpc chains retain their per-effect boundary"
                );
                assert_eq!(report.readback_bytes, 4);
                assert!(report.completion_waited);
                assert_eq!(
                    report.result_copy_bytes, 0,
                    "Fullwide or its final precision boundary must count as the final physical writer"
                );
            }
        }
    }

    #[test]
    #[ignore = "requires native GPU backend; cancellation after status must abort before downstream effects"]
    fn native_fullwide_late_cancellation_aborts_before_downstream_dispatch() {
        let _fullwide_route = ForceFullwideRouteGuard::new();
        let _packages = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new().expect("native GPU runtime");
        let frame = GpuFrame::upload_image(&host_fusion_test_image(false), 16, false).unwrap();
        let mut effects = vec![crate::effects::default_effect(
            plugin_api::BUILTIN_LEVELS_ID,
        )];
        effects.extend(host_fusion_effects(50_000.0, 0.625, 4.0, 2.0));
        effects.push(crate::effects::default_effect(
            plugin_api::BUILTIN_LEVELS_ID,
        ));
        let not_cancelled = || false;
        let plan = runtime
            .resolve_effect_chain(&frame, &effects, false, 16, &not_cancelled, false)
            .expect("chain preflight");
        let polls = std::cell::Cell::new(0u8);
        let cancel_after_status = || {
            let next = polls.get() + 1;
            polls.set(next);
            next == 6
        };
        let failure = runtime
            .dispatch_validated_chain(&frame, plan, &cancel_after_status, Instant::now())
            .err()
            .expect("late cancellation must stop the downstream segment");
        assert_eq!(failure.code, "RENDER_SUPERSEDED");
        assert!(failure.message.contains("after fullwide status completion"));
    }

    #[test]
    #[ignore = "native GPU performance diagnostic; paired Q34 versus Fullwide 32-bpc HD/UHD dispatch and completion fence"]
    fn native_q34_vs_fullwide_50k_hd_uhd_fenced_abba_benchmark() -> crate::Result<()> {
        fn upper_median_ms(values: &[f64]) -> f64 {
            let mut ordered = values.to_vec();
            ordered.sort_by(f64::total_cmp);
            ordered[ordered.len() / 2]
        }

        fn exact_bits_match(expected: &Image, actual: &Image, label: &str) {
            assert_eq!(
                [actual.width, actual.height],
                [expected.width, expected.height],
                "{label}"
            );
            assert_eq!(actual.pixels.len(), expected.pixels.len(), "{label}");
            for (pixel, (want, got)) in expected.pixels.iter().zip(&actual.pixels).enumerate() {
                for channel in 0..4 {
                    assert_eq!(
                        want[channel].to_bits(),
                        got[channel].to_bits(),
                        "{label} pixel={pixel} channel={channel}"
                    );
                }
            }
        }

        fn oracle_stats(expected: &Image, actual: &Image, label: &str) -> (f32, usize, usize) {
            assert_eq!(
                [actual.width, actual.height],
                [expected.width, expected.height]
            );
            assert_eq!(actual.pixels.len(), expected.pixels.len());
            let mut max_abs = 0.0f32;
            let mut over_tolerance = 0usize;
            let mut channels = 0usize;
            for (got, want) in actual
                .pixels
                .iter()
                .flatten()
                .zip(expected.pixels.iter().flatten())
            {
                let delta = (got - want).abs();
                max_abs = max_abs.max(delta);
                over_tolerance += usize::from(delta > 2.0e-6);
                channels += 1;
            }
            assert_eq!(over_tolerance, 0, "{label}: CPU oracle exceeds 2e-6");
            (max_abs, over_tolerance, channels)
        }

        fn prepare_dispatch(
            runtime: &mut Runtime,
            frame: &GpuFrame,
            effects: &[Effect],
            force_fullwide: bool,
            not_cancelled: &dyn Fn() -> bool,
        ) -> crate::Result<(GpuFrame, GpuEffectReport, f64, f64)> {
            let preflight_started = Instant::now();
            let plan = if force_fullwide {
                let _fullwide = ForceFullwideRouteGuard::new();
                runtime.resolve_effect_chain(frame, effects, false, 32, not_cancelled, false)?
            } else {
                runtime.resolve_effect_chain(frame, effects, false, 32, not_cancelled, false)?
            };
            let preflight_ms = preflight_started.elapsed().as_secs_f64() * 1000.0;
            if force_fullwide {
                assert!(matches!(
                    &plan.prepared[0].route,
                    PreparedRoute::FullwideTurbulence(_)
                ));
            } else {
                assert!(plan.prepared[0].fusion_fixed_q34_turbulence);
                assert!(plan.prepared[0].prepare_extent.is_none());
            }
            let started = Instant::now();
            let (output, report) =
                runtime.dispatch_validated_chain(frame, plan, not_cancelled, Instant::now())?;
            // Q34 has no status-word readback; Fullwide has a 4-byte status
            // readback. The same empty-queue sentinel closes both timed arms.
            output.wait_for_gpu_completion()?;
            let fenced_ms = started.elapsed().as_secs_f64() * 1000.0;
            assert_eq!(report.effect_passes, 1);
            assert_eq!(report.precision_passes, 0);
            assert_eq!(report.result_copy_bytes, 0);
            if force_fullwide {
                assert_eq!(report.readback_bytes, 4);
                assert!(report.completion_waited);
            } else {
                assert_eq!(report.readback_bytes, 0);
                assert!(!report.completion_waited);
            }
            Ok((output, report, preflight_ms, fenced_ms))
        }

        let effects = host_fusion_effects(50_000.0, 0.625, 4.0, 2.0);
        let turbulence = effects.first().expect("Turbulence fixture").clone();
        let not_cancelled = || false;
        for (label, width, height) in [("HD", 1920u32, 1080u32), ("UHD", 3840, 2160)] {
            let source_started = Instant::now();
            let mut source = host_fusion_test_image(false);
            source.time = crate::document::Time::new(45, 24)?;
            let tile = source.pixels.clone();
            source.width = width;
            source.height = height;
            source.pixels = (0..width as usize * height as usize)
                .map(|index| tile[index % tile.len()])
                .collect();
            let source_prep_ms = source_started.elapsed().as_secs_f64() * 1000.0;

            let oracle_started = Instant::now();
            let mut expected = source.clone();
            let cpu_effects = fullwide_cpu_reference_effects(std::slice::from_ref(&turbulence));
            crate::effects::try_apply_precision(&mut expected, &cpu_effects, false)
                .expect("independent CPU reference succeeds");
            assert_fullwide_cpu_reference_changed(&source, &expected);
            let cpu_oracle_ms = oracle_started.elapsed().as_secs_f64() * 1000.0;

            let _packages = enable_fusion_packages_for_test();
            let upload_started = Instant::now();
            let frame = GpuFrame::upload_image(&source, 32, false)?;
            let upload_ms = upload_started.elapsed().as_secs_f64() * 1000.0;
            let mut runtime = Runtime::new()?;

            // Untimed full-frame correctness precheck for both selected routes.
            let (q_precheck, q_report, q_pipeline_preflight_ms, q_first_fenced_ms) =
                prepare_dispatch(&mut runtime, &frame, &effects[..1], false, &not_cancelled)?;
            let q_precheck_pixels = q_precheck.readback_image()?;
            let q_stats = oracle_stats(&expected, &q_precheck_pixels, "Q34 precheck");
            drop(q_precheck_pixels);
            drop(q_precheck);
            let (wide_precheck, wide_report, wide_pipeline_preflight_ms, wide_first_fenced_ms) =
                prepare_dispatch(&mut runtime, &frame, &effects[..1], true, &not_cancelled)?;
            let wide_precheck_pixels = wide_precheck.readback_image()?;
            let wide_stats = oracle_stats(&expected, &wide_precheck_pixels, "Fullwide precheck");
            drop(wide_precheck_pixels);
            drop(wide_precheck);

            let mut q_warmup_ms = Vec::with_capacity(3);
            let mut wide_warmup_ms = Vec::with_capacity(3);
            for _ in 0..3 {
                let (output, _, _, elapsed) =
                    prepare_dispatch(&mut runtime, &frame, &effects[..1], false, &not_cancelled)?;
                q_warmup_ms.push(elapsed);
                drop(output);
                let (output, _, _, elapsed) =
                    prepare_dispatch(&mut runtime, &frame, &effects[..1], true, &not_cancelled)?;
                wide_warmup_ms.push(elapsed);
                drop(output);
            }

            let mut q_samples_ms = Vec::with_capacity(20);
            let mut wide_samples_ms = Vec::with_capacity(20);
            let mut final_q = None;
            let mut final_wide = None;
            for block in 0..10 {
                // Twenty observations per arm in ten interleaved ABBA blocks.
                for force_fullwide in [false, true, true, false] {
                    let (output, _, _, elapsed) = prepare_dispatch(
                        &mut runtime,
                        &frame,
                        &effects[..1],
                        force_fullwide,
                        &not_cancelled,
                    )?;
                    if force_fullwide {
                        wide_samples_ms.push(elapsed);
                        if block == 9 && wide_samples_ms.len() == 20 {
                            final_wide = Some(output);
                        } else {
                            drop(output);
                        }
                    } else {
                        q_samples_ms.push(elapsed);
                        if block == 9 && q_samples_ms.len() == 20 {
                            final_q = Some(output);
                        } else {
                            drop(output);
                        }
                    }
                }
            }
            assert_eq!(q_samples_ms.len(), 20, "Q34 sample count");
            assert_eq!(wide_samples_ms.len(), 20, "Fullwide sample count");
            let q_final_pixels = final_q
                .expect("final Q34 timed dispatch output")
                .readback_image()?;
            let q_final_stats = oracle_stats(&expected, &q_final_pixels, "Q34 timed final output");
            drop(q_final_pixels);
            let wide_final_pixels = final_wide
                .expect("final Fullwide timed dispatch output")
                .readback_image()?;
            let wide_final_stats =
                oracle_stats(&expected, &wide_final_pixels, "Fullwide timed final output");
            drop(wide_final_pixels);
            let input_after = frame.readback_image()?;
            exact_bits_match(&source, &input_after, "benchmark input remains immutable");

            eprintln!(
                "Q34_FULLWIDE_ABBA {{\"resolution\":\"{label}\",\"width\":{width},\"height\":{height},\"depth_bpc\":32,\"time\":\"45/24\",\"offset_x\":50000,\"scale\":2,\"octaves\":4,\"amount\":0.625,\"source_prep_ms\":{source_prep_ms:.3},\"cpu_oracle_ms\":{cpu_oracle_ms:.3},\"upload_ms\":{upload_ms:.3},\"Q34_pipeline_preflight_ms\":{q_pipeline_preflight_ms:.3},\"Fullwide_pipeline_preflight_ms\":{wide_pipeline_preflight_ms:.3},\"Q34_first_fenced_ms\":{q_first_fenced_ms:.3},\"Fullwide_first_fenced_ms\":{wide_first_fenced_ms:.3},\"Q34_warmups_fenced_ms\":{q_warmup_ms:?},\"Fullwide_warmups_fenced_ms\":{wide_warmup_ms:?},\"Q34_ABBA_samples_fenced_ms\":{q_samples_ms:?},\"Fullwide_ABBA_samples_fenced_ms\":{wide_samples_ms:?},\"Q34_upper_median_ms\":{:.3},\"Fullwide_upper_median_ms\":{:.3},\"Q34_worst_ms\":{:.3},\"Fullwide_worst_ms\":{:.3},\"Q34_precheck_max_abs\":{},\"Fullwide_precheck_max_abs\":{},\"Q34_final_max_abs\":{},\"Fullwide_final_max_abs\":{},\"Q34_effect_passes\":{},\"Fullwide_effect_passes\":{},\"Q34_status_readback_bytes\":{},\"Fullwide_status_readback_bytes\":{},\"result_copy_bytes_both\":0,\"oracle\":\"independent full-frame CPU tolerance 2e-6 passed before and after timing\",\"timed_boundary\":\"render dispatch through empty-queue completion fence; CPU oracle/transfers excluded\",\"source_immutable\":true}}",
                upper_median_ms(&q_samples_ms),
                upper_median_ms(&wide_samples_ms),
                q_samples_ms.iter().copied().fold(0.0f64, f64::max),
                wide_samples_ms.iter().copied().fold(0.0f64, f64::max),
                q_stats.0,
                wide_stats.0,
                q_final_stats.0,
                wide_final_stats.0,
                q_report.effect_passes,
                wide_report.effect_passes,
                q_report.readback_bytes,
                wide_report.readback_bytes,
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "native GPU performance diagnostic; Fullwide 32-bpc HD/UHD Runtime dispatch with CPU oracle and transfers outside the timed fence"]
    fn native_fullwide_32bpc_hd_uhd_fenced_runtime_benchmark() -> crate::Result<()> {
        let _fullwide_route = ForceFullwideRouteGuard::new();
        fn upper_median_ms(values: &[f64]) -> f64 {
            let mut ordered = values.to_vec();
            ordered.sort_by(f64::total_cmp);
            ordered[ordered.len() / 2]
        }

        fn assert_fullwide_report(report: &GpuEffectReport, phase: &str) {
            assert_eq!(report.effect_passes, 1, "{phase}");
            assert_eq!(report.precision_passes, 0, "32-bpc route: {phase}");
            assert_eq!(report.readback_bytes, 4, "status word only: {phase}");
            assert_eq!(report.result_copy_bytes, 0, "{phase}");
            assert!(
                report.completion_waited,
                "status fence must complete: {phase}"
            );
        }

        fn exact_bits_match(expected: &Image, actual: &Image, label: &str) {
            assert_eq!(
                [actual.width, actual.height],
                [expected.width, expected.height]
            );
            assert_eq!(actual.pixels.len(), expected.pixels.len());
            for (index, (expected, actual)) in
                expected.pixels.iter().zip(&actual.pixels).enumerate()
            {
                for channel in 0..4 {
                    assert_eq!(
                        expected[channel].to_bits(),
                        actual[channel].to_bits(),
                        "{label}: pixel={index} channel={channel}"
                    );
                }
            }
        }

        let not_cancelled = || false;
        let effects = [host_fusion_effects(50_000.0, 0.625, 4.0, 2.0)
            .into_iter()
            .next()
            .expect("Fullwide Turbulence fixture")];
        for (label, width, height) in [("HD", 1920u32, 1080u32), ("UHD", 3840, 2160)] {
            let source_started = Instant::now();
            let mut source = host_fusion_test_image(false);
            let tile = source.pixels.clone();
            source.width = width;
            source.height = height;
            source.pixels = (0..width as usize * height as usize)
                .map(|index| tile[index % tile.len()])
                .collect();
            let source_prep_ms = source_started.elapsed().as_secs_f64() * 1000.0;

            // Compute the independent full-frame CPU oracle before any timed GPU
            // dispatch. Its cost is reported separately and never enters samples.
            let cpu_started = Instant::now();
            let mut expected = source.clone();
            let cpu_effects = fullwide_cpu_reference_effects(&effects);
            crate::effects::try_apply_precision(&mut expected, &cpu_effects, false)
                .expect("independent CPU Fullwide reference succeeds");
            assert_fullwide_cpu_reference_changed(&source, &expected);
            let cpu_oracle_ms = cpu_started.elapsed().as_secs_f64() * 1000.0;

            // Install the external WGSL registry only after the independent CPU oracle.
            // The scoped guard resets it to empty at the end of this workload.
            let _packages = enable_fusion_packages_for_test();
            let upload_started = Instant::now();
            let frame = GpuFrame::upload_image(&source, 32, false)?;
            let upload_ms = upload_started.elapsed().as_secs_f64() * 1000.0;
            let mut runtime = Runtime::new()?;
            let prepare = |runtime: &mut Runtime| -> crate::Result<ValidatedEffectChain> {
                let plan = runtime.resolve_effect_chain(
                    &frame,
                    &effects,
                    false,
                    32,
                    &not_cancelled,
                    false,
                )?;
                assert!(matches!(
                    &plan.prepared[0].route,
                    PreparedRoute::FullwideTurbulence(_)
                ));
                Ok(plan)
            };
            let preflight_started = Instant::now();
            let cold_plan = prepare(&mut runtime)?;
            let preflight_ms = preflight_started.elapsed().as_secs_f64() * 1000.0;

            // Runtime dispatch waits for the 4-byte status map and health check;
            // this timing excludes plan preparation and image readback.
            let cold_started = Instant::now();
            let (cold_output, cold_report) = runtime.dispatch_validated_chain(
                &frame,
                cold_plan,
                &not_cancelled,
                Instant::now(),
            )?;
            let cold_dispatch_ms = cold_started.elapsed().as_secs_f64() * 1000.0;
            assert_fullwide_report(&cold_report, "first dispatch");
            let cold_pixels = cold_output.readback_image()?;
            exact_bits_match(&expected, &cold_pixels, "cold Fullwide output");
            drop(cold_pixels);

            let mut warmup_dispatch_ms = Vec::with_capacity(3);
            for warmup in 0..3 {
                let plan = prepare(&mut runtime)?;
                let started = Instant::now();
                let (output, report) = runtime.dispatch_validated_chain(
                    &frame,
                    plan,
                    &not_cancelled,
                    Instant::now(),
                )?;
                warmup_dispatch_ms.push(started.elapsed().as_secs_f64() * 1000.0);
                assert_fullwide_report(&report, &format!("warmup {warmup}"));
                drop(output);
            }

            let mut samples_ms = Vec::with_capacity(10);
            let mut final_output = None;
            for sample in 0..10 {
                let plan = prepare(&mut runtime)?;
                let started = Instant::now();
                let (output, report) = runtime.dispatch_validated_chain(
                    &frame,
                    plan,
                    &not_cancelled,
                    Instant::now(),
                )?;
                samples_ms.push(started.elapsed().as_secs_f64() * 1000.0);
                assert_fullwide_report(&report, &format!("warm sample {sample}"));
                if sample == 9 {
                    final_output = Some(output);
                }
            }
            let warm_upper_median_ms = upper_median_ms(&samples_ms);
            let warm_pixels = final_output
                .expect("last warm sample returns its owned frame")
                .readback_image()?;
            exact_bits_match(&expected, &warm_pixels, "warm Fullwide output");
            drop(warm_pixels);
            let input_after = frame.readback_image()?;
            exact_bits_match(&source, &input_after, "Fullwide input remains immutable");

            eprintln!(
                "FULLWIDE_RUNTIME_BENCH {{\"resolution\":\"{label}\",\"width\":{width},\"height\":{height},\"depth_bpc\":32,\"route\":\"FullwideTurbulence\",\"source_prep_ms\":{source_prep_ms:.3},\"cpu_oracle_ms\":{cpu_oracle_ms:.3},\"upload_ms\":{upload_ms:.3},\"preflight_ms\":{preflight_ms:.3},\"first_dispatch_fenced_ms\":{cold_dispatch_ms:.3},\"warmups_fenced_ms\":{warmup_dispatch_ms:?},\"ten_sample_fenced_ms\":{samples_ms:?},\"warm_upper_median_ms\":{warm_upper_median_ms:.3},\"oracle\":\"full-frame exact f32 bits passed\",\"status_readback_bytes\":4,\"source_immutable\":true}}"
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU backend; cloned texture handles must be rejected as aliased dispatch resources"]
    fn native_fullwide_dispatch_refuses_cloned_texture_handle_alias() -> crate::Result<()> {
        let _fullwide_route = ForceFullwideRouteGuard::new();
        let _packages = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new()?;
        let frame = GpuFrame::upload_image(&host_fusion_test_image(false), 16, false)?;
        let effects = [host_fusion_effects(50_000.0, 0.625, 4.0, 2.0)
            .into_iter()
            .next()
            .expect("Fullwide Turbulence fixture")];
        let not_cancelled = || false;
        let plan =
            runtime.resolve_effect_chain(&frame, &effects, false, 16, &not_cancelled, false)?;
        let PreparedRoute::FullwideTurbulence(params) = plan.prepared[0].route else {
            panic!("fixture must select Fullwide")
        };
        let texture = frame.texture_arc();
        let cloned_texture_handle = texture.as_ref().clone();
        assert!(!std::ptr::eq(texture.as_ref(), &cloned_texture_handle));
        assert_eq!(texture.as_ref(), &cloned_texture_handle);
        let context = frame.context();
        let result = runtime
            .fullwide_pipeline
            .as_ref()
            .expect("Fullwide pipeline created during preflight")
            .dispatch_into(crate::fullwide_gpu_runtime::Dispatch {
                source: texture.as_ref(),
                destination: &cloned_texture_handle,
                source_context: &context,
                destination_context: &context,
                params,
                cancelled: &not_cancelled,
                pipeline_lock_held: false,
            });
        assert!(result
            .expect_err("cloned source/destination texture handles alias")
            .contains("incompatible"));
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU backend; validates outer terminal-scope cleanup after Fullwide failure"]
    fn native_fullwide_failure_closes_outer_terminal_scope_before_reuse() -> crate::Result<()> {
        let _fullwide_route = ForceFullwideRouteGuard::new();
        let _packages = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new()?;
        let frame = GpuFrame::upload_image(&host_fusion_test_image(false), 16, false)?;
        let mut effects = vec![crate::effects::default_effect(
            plugin_api::BUILTIN_LEVELS_ID,
        )];
        effects.push(
            host_fusion_effects(50_000.0, 0.625, 4.0, 2.0)
                .into_iter()
                .next()
                .expect("Fullwide Turbulence fixture"),
        );
        effects.push(crate::effects::default_effect(
            plugin_api::BUILTIN_LEVELS_ID,
        ));
        let not_cancelled = || false;
        let context = frame.context();
        let fixture = host_fusion_test_image(false);
        let backdrop = GpuFrame::upload_image(&fixture, 16, false)?;
        let target_output = GpuFrame::upload_image(&fixture, 16, false)?;
        let target = TerminalBlendTarget {
            context,
            backdrop: backdrop.texture_arc(),
            output: target_output.texture_arc(),
            width: frame.width(),
            height: frame.height(),
            blend_mode: 0,
        };
        let mut fault_plan =
            runtime.resolve_effect_chain(&frame, &effects, false, 16, &not_cancelled, false)?;
        let PreparedRoute::FullwideTurbulence(params) = &mut fault_plan.prepared[1].route else {
            panic!("fixture must select Fullwide")
        };
        params.values[2] = [0; 4];
        let fault = runtime
            .dispatch_validated_chain_inner(
                &frame,
                fault_plan,
                &not_cancelled,
                Instant::now(),
                Some(&target),
            )
            .err()
            .expect("shader status refusal must close the outer scope");
        assert_eq!(fault.code, "GPU_EFFECT_ERROR");
        assert!(fault.message.contains("InvalidShaderControls"));

        let cancel_plan =
            runtime.resolve_effect_chain(&frame, &effects, false, 16, &not_cancelled, false)?;
        assert!(matches!(
            cancel_plan.prepared[1].route,
            PreparedRoute::FullwideTurbulence(_)
        ));
        let polls = std::cell::Cell::new(0u8);
        let cancel_after_status = || {
            let next = polls.get() + 1;
            polls.set(next);
            next == 6
        };
        let cancelled = runtime
            .dispatch_validated_chain_inner(
                &frame,
                cancel_plan,
                &cancel_after_status,
                Instant::now(),
                Some(&target),
            )
            .err()
            .expect("late cancellation must close the outer scope");
        assert_eq!(cancelled.code, "RENDER_SUPERSEDED");
        assert!(cancelled
            .message
            .contains("after fullwide status completion"));

        let recovered =
            runtime.resolve_effect_chain(&frame, &effects, false, 16, &not_cancelled, false)?;
        let (output, report) = runtime.dispatch_validated_chain_inner(
            &frame,
            recovered,
            &not_cancelled,
            Instant::now(),
            Some(&target),
        )?;
        assert!(output.is_some());
        assert_eq!(report.readback_bytes, 4);
        runtime
            .gpu
            .context
            .ensure_healthy()
            .map_err(|message| error("GPU_DEVICE_ERROR", "gpu-effects.fullwide-test", &message))?;
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU backend; nonzero status must stop a middle chain before downstream effects"]
    fn native_fullwide_status_fault_aborts_middle_chain_before_downstream_dispatch() {
        let _fullwide_route = ForceFullwideRouteGuard::new();
        let _packages = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new().expect("native GPU runtime");
        let frame = GpuFrame::upload_image(&host_fusion_test_image(false), 16, false).unwrap();
        let mut effects = vec![crate::effects::default_effect(
            plugin_api::BUILTIN_LEVELS_ID,
        )];
        effects.extend(host_fusion_effects(50_000.0, 0.625, 4.0, 2.0));
        effects.push(crate::effects::default_effect(
            plugin_api::BUILTIN_LEVELS_ID,
        ));
        let cancelled = || false;
        let mut plan = runtime
            .resolve_effect_chain(&frame, &effects, false, 16, &cancelled, true)
            .expect("chain preflight");
        let PreparedRoute::FullwideTurbulence(params) = &mut plan.prepared[1].route else {
            panic!("expected fullwide route")
        };
        // Force the shader's invalid-control status, which cannot be produced
        // by validated worker controls, to exercise the consumer boundary.
        params.values[2] = [0, 0, 0, 0];
        let failure = runtime
            .dispatch_validated_chain(&frame, plan, &cancelled, Instant::now())
            .err()
            .expect("nonzero fullwide shader status must refuse the chain");
        assert_eq!(failure.code, "GPU_EFFECT_ERROR");
        assert!(failure.message.contains("InvalidShaderControls"));
    }

    #[test]
    fn turbulence_cache_layout_accepts_bounded_transforms_and_rejects_large_ranges() {
        let mut values = [0.0f32; MAX_PARAMETERS];
        values[1] = 64.0; // scale
        values[2] = -31.5; // negative X translation
        values[3] = 18.25;
        values[4] = 37.0;
        values[5] = 0.2;
        values[6] = -0.4;
        values[8] = 4.0;
        values[9] = 2.0;
        let layout = turbulence_cache_layout(1920, 1080, 0.5, &values).unwrap();
        assert!(layout.atlas_width > 0 && layout.atlas_width <= 1920);
        assert!(layout.atlas_height > 0 && layout.atlas_height <= 1080);
        assert!(layout.octaves[..4]
            .iter()
            .all(|bound| bound.width > 0 && bound.height > 0));
        assert!(layout.octaves[0].origin_x < 0);

        values[5] = 0.37;
        for (octaves, lacunarity) in [(1.0, 1.0), (2.0, 1.5), (4.0, 2.0)] {
            values[8] = octaves;
            values[9] = lacunarity;
            assert!(
                turbulence_cache_layout(192, 128, 7.0 / 24.0, &values).is_some(),
                "the direct/cache pixel fixture is eligible at {octaves} octaves"
            );
        }

        values[1] = 2.0;
        values[8] = 4.0;
        values[9] = 4.0;
        assert!(turbulence_cache_layout(1920, 1080, 0.5, &values).is_none());
        values[8] = 8.0;
        assert!(turbulence_cache_layout(1920, 1080, 0.5, &values).is_none());
    }

    #[test]
    fn cache_route_requires_32_bit_four_octave_uhd_layout() {
        let mut values = [0.0f32; MAX_PARAMETERS];
        values[1] = 64.0;
        values[2] = -31.5;
        values[3] = 18.25;
        values[4] = 37.0;
        values[5] = 0.37;
        values[6] = -0.4;
        values[8] = 4.0;
        values[9] = 2.0;

        assert!(turbulence_cache_layout(3840, 2160, 7.0 / 24.0, &values).is_some());
        assert!(use_exact_turbulence_cache_route(3840, 2160, 32, &values));
        assert!(!use_exact_turbulence_cache_route(3840, 2160, 8, &values));
        assert!(!use_exact_turbulence_cache_route(3840, 2160, 16, &values));
        assert!(!use_exact_turbulence_cache_route(1920, 1080, 32, &values));
        assert!(!use_exact_turbulence_cache_route(3840, 2159, 32, &values));

        for octaves in [1.0, 2.0, 3.0] {
            values[8] = octaves;
            assert!(turbulence_cache_layout(3840, 2160, 7.0 / 24.0, &values).is_some());
            assert!(!use_exact_turbulence_cache_route(3840, 2160, 32, &values));
        }

        values[8] = 4.0;
        assert!(use_exact_turbulence_cache_route(3840, 2160, 32, &values));
        assert!(enable_exact_turbulence_cache(3840, 2160, 7.0 / 24.0, &mut values).is_some());
        assert_eq!(values[TURBULENCE_CACHE_LAYOUT_START], 1.0);
    }

    #[test]
    fn zero_alpha_direct_route_requires_a_finite_bounded_coordinate_envelope() {
        let mut values = [0.0; MAX_PARAMETERS];
        values[1] = f32::from_bits(0x426d_40cd);
        values[4] = f32::from_bits(0x4112_e333);
        values[5] = 0.37;
        values[6] = -0.4;
        values[7] = 37.0;
        values[8] = 8.0;
        values[9] = 2.0;
        values[10] = 0.5;
        assert!(turbulence_zero_alpha_envelope_safe(
            3840,
            2160,
            19.0 / 12.0,
            &values
        ));
        assert!(turbulence_zero_alpha_envelope_safe(
            1920,
            1080,
            19.0 / 12.0,
            &values
        ));

        assert!(!turbulence_zero_alpha_envelope_safe(0, 2160, 1.0, &values));
        assert!(!turbulence_zero_alpha_envelope_safe(
            8193, 2160, 1.0, &values
        ));
        assert!(!turbulence_zero_alpha_envelope_safe(
            3840,
            2160,
            f32::INFINITY,
            &values
        ));
        values[5] = 10.0;
        assert!(!turbulence_zero_alpha_envelope_safe(
            3840,
            2160,
            f32::MAX,
            &values
        ));
        values[5] = 0.37;
        values[2] = 100_001.0;
        assert!(!turbulence_zero_alpha_envelope_safe(
            3840, 2160, 1.0, &values
        ));
        values[2] = 0.0;
        values[9] = 4.0;
        assert!(turbulence_zero_alpha_envelope_safe(
            3840,
            2160,
            19.0 / 12.0,
            &values
        ));
        values[9] = 4.01;
        assert!(!turbulence_zero_alpha_envelope_safe(
            3840,
            2160,
            19.0 / 12.0,
            &values
        ));
    }

    #[test]
    #[ignore = "requires native GPU; compares mapped Q34 zero-alpha shortcut with the unchanged regular shader"]
    fn native_mapped_q34_zero_alpha_matches_regular_shader_hidden_hdr_and_signed_zero(
    ) -> crate::Result<()> {
        let _packages = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new()?;
        let image = host_fusion_test_image(true);
        let frame = GpuFrame::upload_image(&image, 32, true)?;
        let effect = host_fusion_effects(31.0, 0.625, 4.0, 2.0)
            .into_iter()
            .next()
            .expect("Turbulence fixture");
        let domain = TurbulenceDomain {
            local_from_target: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            local_extent: [f64::from(image.width), f64::from(image.height)],
        };
        let not_cancelled = || false;
        let shortcut = runtime.resolve_effect_chain_with_turbulence_domain(
            &frame,
            std::slice::from_ref(&effect),
            true,
            32,
            Some(&domain),
            &not_cancelled,
            false,
        )?;
        assert_eq!(shortcut.prepared[0].values[TURBULENCE_Q34_MARKER_SLOT], 2.0);
        assert!(runtime
            .pipelines
            .keys()
            .any(|key| { key.shader == TURBULENCE_Q34_ZERO_ALPHA_SHADER }));
        let (shortcut_frame, shortcut_report) =
            runtime.dispatch_validated_chain(&frame, shortcut, &not_cancelled, Instant::now())?;
        assert_eq!(shortcut_report.effect_passes, 1);
        let shortcut_image = shortcut_frame.readback_image()?;

        runtime.force_disable_zero_alpha_optimization = true;
        let regular = runtime.resolve_effect_chain_with_turbulence_domain(
            &frame,
            std::slice::from_ref(&effect),
            true,
            32,
            Some(&domain),
            &not_cancelled,
            false,
        )?;
        assert!(runtime
            .pipelines
            .keys()
            .any(|key| key.shader == TURBULENCE_Q34_SHADER));
        let (regular_frame, regular_report) =
            runtime.dispatch_validated_chain(&frame, regular, &not_cancelled, Instant::now())?;
        assert_eq!(regular_report.effect_passes, 1);
        let regular_image = regular_frame.readback_image()?;
        assert_eq!(shortcut_image.pixels.len(), regular_image.pixels.len());
        for (index, (shortcut, regular)) in shortcut_image
            .pixels
            .iter()
            .zip(&regular_image.pixels)
            .enumerate()
        {
            for channel in 0..4 {
                assert_eq!(
                    shortcut[channel].to_bits(),
                    regular[channel].to_bits(),
                    "mapped Q34 zero-alpha mismatch pixel={index} channel={channel}"
                );
            }
        }
        Ok(())
    }

    fn q34_test_params(values: &[f32; MAX_PARAMETERS]) -> std::collections::BTreeMap<String, f64> {
        [
            "amount",
            "scale",
            "offset_x",
            "offset_y",
            "rotation",
            "speed",
            "phase",
            "seed",
            "octaves",
            "lacunarity",
            "persistence",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, key)| (key.to_owned(), f64::from(values[i])))
        .collect()
    }

    fn qmul_i32_limb_reference(a: i64, b: i32) -> i64 {
        let bits = a as u64;
        let lo = bits as u32;
        let hi = (bits >> 32) as u32;
        let bb = b as u32;
        let a0 = u64::from(lo & 0xffff);
        let a1 = u64::from(lo >> 16);
        let b0 = u64::from(bb & 0xffff);
        let b1 = u64::from(bb >> 16);
        let w0 = a0 * b0;
        let t = a1 * b0 + (w0 >> 16);
        let w1 = (t & 0xffff) + a0 * b1;
        let prod_lo = ((w1 << 16) | (w0 & 0xffff)) as u32;
        let prod_hi = (a1 * b1 + (t >> 16) + (w1 >> 16)) as u32;
        let corrected_hi = prod_hi
            .wrapping_add(hi.wrapping_mul(bb))
            .wrapping_sub(if b < 0 { lo } else { 0 });
        ((u64::from(corrected_hi) << 32) | u64::from(prod_lo)) as i64
    }

    #[test]
    fn fixed_q30_34_host_words_cover_signed_fraction_and_full_slope_sum_bounds() {
        let mut values = [0.0f32; MAX_PARAMETERS];
        values[0] = 0.625;
        values[1] = 2.0;
        values[2] = -31.5;
        values[3] = 18.25;
        values[4] = 37.0;
        values[5] = 0.37;
        values[6] = -0.4;
        values[7] = 37.0;
        values[8] = 5.0;
        values[9] = 1.4;
        values[10] = 0.5;
        let words = turbulence_q30_34_words(31, 17, 1.25, &q34_test_params(&values)).unwrap();
        assert_eq!(words.len(), 96);
        assert_ne!(words[1], 0);
        let negative_slope = (u64::from(words[2]) | (u64::from(words[3]) << 32)) as i64;
        assert!(negative_slope < 0);
        let mut simple = [0.0f32; MAX_PARAMETERS];
        simple[0] = 0.5;
        simple[1] = 2.0;
        simple[8] = 5.0;
        simple[9] = 1.0;
        simple[10] = 0.5;
        let exact = turbulence_q30_34_words(10, 8, 0.0, &q34_test_params(&simple)).unwrap();
        assert_eq!(&exact[..12], &[0, 2, 0, 0, 0, 10, 0, 0, 0, 2, 0, 8]);
        assert!(turbulence_q30_34_words(0, 17, 1.25, &q34_test_params(&values)).is_none());
        for octaves in 1..=8 {
            values[8] = octaves as f32;
            assert!(
                turbulence_q30_34_words(31, 17, 1.25, &q34_test_params(&values)).is_some(),
                "integer octave count {octaves} stays admitted inside the existing envelope"
            );
        }
        values[8] = 0.0;
        assert!(turbulence_q30_34_words(31, 17, 1.25, &q34_test_params(&values)).is_none());
        values[8] = 9.0;
        assert!(turbulence_q30_34_words(31, 17, 1.25, &q34_test_params(&values)).is_none());
        values[8] = 4.0;
        values[9] = 2.0;
        values[1] = 2.0;
        values[2] = 100_000.0;
        assert!(
            turbulence_q30_34_words(31, 17, 1.25, &q34_test_params(&values)).is_none(),
            "new low-octave precision envelope refuses large scalar affine coordinates"
        );
        values[8] = 8.0;
        values[9] = 4.0;
        assert!(
            turbulence_q30_34_words(31, 17, 1.25, &q34_test_params(&values)).is_none(),
            "existing signed-i64 coordinate envelope still refuses an over-bound route"
        );
        let mut precise = q34_test_params(&simple);
        precise.insert("offset_x".into(), -31.50000011920929);
        precise.insert("speed".into(), 0.37);
        precise.insert("phase".into(), -0.4);
        let packed = turbulence_q30_34_words(31, 17, 7.0 / 24.0, &precise).unwrap();
        let expected = ((((15.5 + (-31.50000011920929)) / 2.0) + (7.0 / 24.0) * 0.37 - 0.4)
            * 2.0_f64.powi(34))
        .round_ties_even() as i64;
        assert_eq!(
            (u64::from(packed[4]) | (u64::from(packed[5]) << 32)) as i64,
            expected
        );
    }

    #[test]
    fn fixed_q30_34_domain_coefficients_recenter_at_output_extent() {
        let mut values = [0.0f32; MAX_PARAMETERS];
        values[0] = 0.5;
        values[1] = 2.0;
        values[5] = 0.0;
        values[7] = 1.0;
        values[8] = 1.0;
        values[9] = 1.0;
        values[10] = 0.5;
        let domain = TurbulenceDomain {
            local_from_target: [2.0, 0.0, 0.0, 3.0, -10.0, 7.0],
            local_extent: [100.0, 80.0],
        }
        .validated()
        .unwrap();
        let words = turbulence_q30_34_words_with_domain(
            31,
            17,
            0.0,
            &q34_test_params(&values),
            Some(&domain),
        )
        .unwrap();
        let coefficient = |word| {
            let raw = u64::from(words[word]) | (u64::from(words[word + 1]) << 32);
            (raw as i64) as f64 / 2.0_f64.powi(34)
        };
        assert_eq!(coefficient(0), 1.0);
        assert_eq!(coefficient(2), 0.0);
        assert_eq!(coefficient(6), 0.0);
        assert_eq!(coefficient(8), 1.5);
        assert_eq!(coefficient(10), 16.25);
        // The x/y intercepts map output index (0,0) to local (-10,7), then
        // divide by scale 2. This proves output-size recentering.
        assert_eq!(coefficient(4) - coefficient(0) * 15.5, -5.0);
        assert_eq!(coefficient(10) - coefficient(8) * 8.5, 3.5);
    }

    #[test]
    fn turbulence_domain_validates_affine_and_canonicalizes_signed_zero() {
        let valid = TurbulenceDomain {
            local_from_target: [1.0, -0.0, 0.0, 1.0, -0.0, 0.0],
            local_extent: [180.0, 140.0],
        }
        .validated()
        .unwrap();
        assert_eq!(valid.local_from_target[1].to_bits(), 0.0f64.to_bits());
        assert_eq!(valid.local_from_target[4].to_bits(), 0.0f64.to_bits());
        assert_eq!(valid.cse_words()[0], 1);
        assert_eq!(
            TurbulenceDomain {
                local_from_target: [1.0, 0.0, 2.0, 0.0, 0.0, 0.0],
                local_extent: [180.0, 140.0],
            }
            .validated()
            .unwrap_err()
            .code,
            "INVALID_VALUE"
        );
    }

    #[test]
    fn validated_domain_dispatch_binding_rejects_changed_or_removed_mapping() {
        let first = TurbulenceDomain {
            local_from_target: [1.0, 0.0, 0.0, 1.0, 4.0, 5.0],
            local_extent: [180.0, 140.0],
        }
        .validated()
        .unwrap();
        let second = TurbulenceDomain {
            local_from_target: [1.0, 0.0, 0.0, 1.0, 4.5, 5.0],
            local_extent: [180.0, 140.0],
        }
        .validated()
        .unwrap();
        assert!(ensure_validated_domain_matches(Some(first), Some(first)).is_ok());
        assert_eq!(
            ensure_validated_domain_matches(Some(first), None)
                .unwrap_err()
                .code,
            "GPU_CONTEXT_MISMATCH",
            "the legacy dispatcher must not remove a prepared mapping"
        );
        assert_eq!(
            ensure_validated_domain_matches(Some(first), Some(second))
                .unwrap_err()
                .code,
            "GPU_CONTEXT_MISMATCH",
            "dispatch must not substitute a different mapping"
        );
    }

    #[test]
    fn fixed_q30_34_raw_words_preserve_nan_shaped_payloads_and_negative_odd_products() {
        let mut values = [0.0f32; MAX_PARAMETERS];
        let payload = std::array::from_fn(|i| 0x7fc0_0000u32.wrapping_add(i as u32));
        install_turbulence_q30_34(&mut values, &payload);
        assert_eq!(values[TURBULENCE_Q34_MARKER_SLOT], 2.0);
        for (i, word) in payload.iter().enumerate() {
            assert_eq!(values[TURBULENCE_Q34_WORDS_START + i].to_bits(), *word);
        }
        let uniform = effect_uniform_words(31, 17, true, MAX_PARAMETERS as u32, 1.25, 0, &values);
        assert_eq!(uniform.len() * 4, 1056);
        for (i, word) in payload.iter().enumerate() {
            assert_eq!(uniform[8 + TURBULENCE_Q34_WORDS_START + i], *word);
        }
        // Emulate the shader's limb shift and compare signed odd sums to an
        // independently expressed Euclidean division oracle.
        for sum in [-7_i64, 7, -1, 1, i64::MIN + 1, i64::MAX] {
            let bits = sum as u64;
            let lo = bits as u32;
            let hi = (bits >> 32) as u32;
            let shifted_lo = (lo >> 1) | (hi << 31);
            let shifted_hi = ((hi as i32) >> 1) as u32;
            let shifted = (((shifted_hi as u64) << 32) | u64::from(shifted_lo)) as i64;
            assert_eq!(shifted, sum.div_euclid(2));
        }
    }

    #[test]
    fn fixed_q30_34_signed_limb_products_match_independent_i128_for_both_signs() {
        for a in [
            i64::MIN + 3,
            -0x0123_4567_89ab_cdef_i64,
            -7,
            -1,
            1,
            7,
            0x0123_4567_89ab_cdef_i64,
            i64::MAX - 3,
        ] {
            for b in [i32::MIN + 1, -65537, -3, -1, 1, 3, 65537, i32::MAX] {
                assert_eq!(
                    qmul_i32_limb_reference(a, b),
                    (i128::from(a) * i128::from(b)) as i64,
                    "a={a} b={b}"
                );
            }
        }
        for product in [-7_i64, -5, -3, -1, 1, 3, 5, 7] {
            assert_eq!(
                product.div_euclid(2),
                ((product as u64) >> 1 | ((product as u64 >> 63) << 63)) as i64
            );
        }
    }

    #[test]
    fn all_terminal_turbulence_hue_shader_variants_pass_naga_validation() {
        let variants = [
            TURBULENCE_HUE_TERMINAL_LEGACY_SHADER,
            TURBULENCE_HUE_TERMINAL_LEGACY_ZERO_SHADER,
            TURBULENCE_HUE_TERMINAL_Q34_SHADER,
            TURBULENCE_HUE_TERMINAL_Q34_ZERO_SHADER,
        ];
        for (index, shader) in variants.into_iter().enumerate() {
            let module = wgpu::naga::front::wgsl::parse_str(shader)
                .unwrap_or_else(|error| panic!("terminal shader {index} parse failed: {error}"));
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|error| {
                panic!("terminal shader {index} validation failed: {error:#?}")
            });
            let barriers = shader
                .match_indices("workgroupBarrier();")
                .collect::<Vec<_>>();
            assert_eq!(
                barriers.len(),
                2,
                "Turbulence and Hue need separate RGBA32F boundaries"
            );
            assert!(shader.contains("turbulence_intermediate[local_index] = turbulence_pixel;"));
            assert!(shader.contains("let inter=turbulence_intermediate[local_index];"));
            assert!(shader.contains("hue_intermediate[local_index]=hue_result;"));
            assert!(shader.contains("let stored_hue=hue_intermediate[local_index];"));
            let padded_exit = shader
                .rfind("if !in_bounds { return; }")
                .expect("padded-lane exit after both boundaries");
            assert!(
                padded_exit > barriers[1].0,
                "every lane must cross both barriers before exiting"
            );
            assert!(shader.contains("@binding(4) var terminal_backdrop"));
            assert!(shader.contains("textureLoad(terminal_backdrop"));
        }
    }

    #[test]
    fn all_fixed_q30_34_shader_variants_pass_naga_validation() {
        for source in [
            TURBULENCE_Q34_SHADER,
            TURBULENCE_Q34_ZERO_ALPHA_SHADER,
            TURBULENCE_HUE_Q34_FUSED_SHADER,
            TURBULENCE_HUE_Q34_FUSED_ZERO_ALPHA_SHADER,
        ] {
            let module = wgpu::naga::front::wgsl::parse_str(source)
                .unwrap_or_else(|error| panic!("{}", error.emit_to_string(source)));
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .unwrap_or_else(|error| panic!("Q30.34 WGSL validation failed: {error:?}"));
        }
    }

    #[test]
    fn direct_turbulence_route_uses_frozen_compatible_manifest_and_shader() {
        let current_manifest =
            serde_json::from_slice::<plugin_api::EffectPluginManifest>(TURBULENCE_MANIFEST)
                .unwrap();
        let plugin = RegisteredPlugin {
            manifest_path: std::path::PathBuf::from("shipped/turbulence/aetherflow-effect.json"),
            manifest: current_manifest,
        };
        let direct = legacy_turbulence_direct_plugin(&plugin).unwrap();
        let legacy_fixture =
            serde_json::from_slice::<plugin_api::EffectPluginManifest>(TURBULENCE_LEGACY_MANIFEST)
                .unwrap();
        assert_eq!(direct.manifest, legacy_fixture);
        assert_eq!(direct.manifest.parameters, plugin.manifest.parameters);
        assert_eq!(
            direct.manifest.gpu.as_ref().unwrap().pass_entry_points(),
            ["main"]
        );
        assert_eq!(
            plugin.manifest.gpu.as_ref().unwrap().pass_entry_points(),
            ["prepare", "main"]
        );
        assert!(TURBULENCE_LEGACY_SHADER.contains("fn main("));
        assert!(!TURBULENCE_LEGACY_SHADER.contains("fn prepare("));
        assert_eq!(
            Runtime::planned_effect_stages(
                &direct,
                TURBULENCE_LEGACY_SHADER,
                &[0.0; MAX_PARAMETERS],
                1,
            ),
            [0]
        );
        assert_eq!(
            Runtime::planned_effect_stages(&plugin, TURBULENCE_SHADER, &[0.0; MAX_PARAMETERS], 2,),
            [0, 1]
        );

        let mut modified = plugin;
        modified.manifest.description.push_str(" locally modified");
        assert!(legacy_turbulence_direct_plugin(&modified).is_none());
    }

    #[test]
    fn zero_alpha_shader_is_a_single_early_branch_over_the_frozen_shader() {
        let insertion = "if src.a==0.0{let zero_sign=(bitcast<u32>(src.a)^bitcast<u32>(amount))&0x80000000u;let zero_term=bitcast<f32>(zero_sign);let rgb=src.rgb*(1.0-amount)+vec3<f32>(zero_term);textureStore(output_tex,pos,vec4<f32>(rgb,src.a));return;}";
        assert_eq!(
            TURBULENCE_LEGACY_ZERO_ALPHA_SHADER.replace(insertion, ""),
            TURBULENCE_LEGACY_SHADER,
            "optimized sibling must preserve the legacy body byte-for-byte"
        );
        assert_eq!(
            TURBULENCE_LEGACY_ZERO_ALPHA_SHADER
                .matches(insertion)
                .count(),
            1
        );
        assert!(TURBULENCE_HUE_FUSED_ZERO_ALPHA_SHADER
            .contains("let zero_sign=(bitcast<u32>(src.a)^bitcast<u32>(amount))&0x80000000u;"));
        assert!(TURBULENCE_HUE_FUSED_ZERO_ALPHA_SHADER.contains("workgroupBarrier();"));
        assert!(TURBULENCE_HUE_FUSED_ZERO_ALPHA_SHADER
            .contains("turbulence_intermediate[local_index] = turbulence_pixel;"));
    }

    #[test]
    fn turbulence_hue_fusion_route_excludes_atlas_and_non_32_bit_paths() {
        assert!(turbulence_hue_fusion_route_eligible(
            32, false, false, true, true
        ));
        assert!(!turbulence_hue_fusion_route_eligible(
            8, false, false, true, true
        ));
        assert!(!turbulence_hue_fusion_route_eligible(
            16, false, false, true, true
        ));
        assert!(!turbulence_hue_fusion_route_eligible(
            32, true, true, true, true
        ));
        assert!(!turbulence_hue_fusion_route_eligible(
            32, false, true, true, true
        ));
        assert!(!turbulence_hue_fusion_route_eligible(
            32, false, false, false, true
        ));
        assert!(!turbulence_hue_fusion_route_eligible(
            32, false, false, true, false
        ));
    }

    #[test]
    fn q34_direct_turbulence_can_fuse_while_legacy_cache_and_q34_atlas_still_refuse() {
        let mut values = [0.0f32; MAX_PARAMETERS];
        values[8] = TURBULENCE_CACHE_OCTAVES as f32;
        assert!(use_exact_turbulence_cache_route(3840, 2160, 32, &values));

        // The old UHD four-octave predicate only suppresses the LegacyF32
        // route. A direct Q34 effect has no cache-prepare extent and may fuse.
        assert!(turbulence_cache_suppresses_fusion(
            TurbulencePrecision::LegacyF32,
            3840,
            2160,
            32,
            &values,
        ));
        assert!(!turbulence_cache_suppresses_fusion(
            TurbulencePrecision::FixedQ30_34,
            3840,
            2160,
            32,
            &values,
        ));
        assert!(turbulence_hue_fusion_route_eligible(
            32, false, false, true, true
        ));
        // Any actual cache prepare extent, including a Q34 atlas, independently
        // blocks fusion in the route predicate.
        assert!(!turbulence_hue_fusion_route_eligible(
            32, false, true, true, true
        ));
    }

    #[test]
    #[ignore = "requires native GPU; verifies direct Q34 fusion, independent CPU parity, and the real LegacyF32 cache prepare-extent refusal"]
    fn native_q34_uhd_four_octave_pair_fuses_but_legacy_cache_prepare_opts_out() -> crate::Result<()>
    {
        // Build the independent reference before registering the external GPU packages.
        let source = host_fusion_test_image(false);
        let pair = host_fusion_effects(50_000.0, 0.625, 4.0, 2.0);
        let mut expected = source.clone();
        let mut cpu_pair = pair.clone();
        assert_eq!(
            pair.len(),
            2,
            "the native comparison is exactly Turbulence then Hue"
        );
        assert_eq!(pair[0].kind, TURBULENCE_NOISE_ID);
        assert_eq!(pair[1].kind, plugin_api::BUILTIN_HUE_ID);
        assert_eq!(pair[1].amount, 16.92421875);
        cpu_pair[0].kind = "turbulence_noise".into();
        assert_eq!(cpu_pair[0].kind, "turbulence_noise");
        assert_eq!(cpu_pair[1].kind, plugin_api::BUILTIN_HUE_ID);
        assert_eq!(cpu_pair[1].amount, pair[1].amount);
        assert_eq!(
            cpu_pair[1], pair[1],
            "preserve canonical bundled Hue and all of its controls"
        );
        crate::effects::try_apply_precision(&mut expected, &cpu_pair, false)
            .expect("independent CPU Turbulence/Hue reference succeeds");
        apply_cpu_precision_for_fullwide_test(&mut expected, 32)?;
        let _plugins = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new()?;
        let cancelled = || false;
        let time = source.time;
        let small_frame = GpuFrame::upload_image(&source, 32, false)?;
        let direct_plan =
            runtime.resolve_effect_chain(&small_frame, &pair, false, 32, &cancelled, false)?;
        assert!(direct_plan.prepared[0].fusion_fixed_q34_turbulence);
        assert!(direct_plan.prepared[0].prepare_extent.is_none());
        assert_eq!(direct_plan.physical_fusions.len(), 1);
        let (fused, report) = runtime.dispatch_validated_chain(
            &small_frame,
            direct_plan,
            &cancelled,
            Instant::now(),
        )?;
        assert_eq!(report.effect_passes, 1);
        assert_eq!(report.precision_passes, 0);
        let actual = fused.readback_image()?;
        for (pixel, (actual, expected)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
            for channel in 0..4 {
                let delta = (actual[channel] - expected[channel]).abs();
                assert!(
                    delta <= 2.0e-6,
                    "Q34 fused CPU parity pixel={pixel} channel={channel} delta={delta}"
                );
            }
        }

        // The forced cache diagnostic selects the actual LegacyF32 cache
        // prepare-extent route. This countercase is not a Q34-atlas dispatch.
        let context = runtime.gpu.context.clone();
        let texture =
            std::sync::Arc::new(context.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Q34 fusion UHD plan input"),
                size: wgpu::Extent3d {
                    width: 3840,
                    height: 2160,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::STORAGE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            }));
        let uhd_frame = GpuFrame::from_texture(
            context,
            texture,
            3840,
            2160,
            time,
            crate::render::ImageRole::Color,
            32,
            false,
        )?;
        let q34_uhd_plan =
            runtime.resolve_effect_chain(&uhd_frame, &pair, false, 32, &cancelled, false)?;
        assert!(q34_uhd_plan.prepared[0].fusion_fixed_q34_turbulence);
        assert!(q34_uhd_plan.prepared[0].prepare_extent.is_none());
        assert_eq!(q34_uhd_plan.physical_fusions.len(), 1);
        // The original 50k-offset, scale-2 transform intentionally exceeds
        // the cache envelope. Keep its direct Q34 parity case above; use the
        // supported canonical 4-octave transform only for this forced legacy
        // cache-route countercase, preserving Hue, amount, time, HDR and depth.
        let mut cache_pair = pair.clone();
        cache_pair[0].params.insert("scale".into(), 70.0);
        cache_pair[0].params.insert("offset_x".into(), 0.0);
        cache_pair[0].params.insert("offset_y".into(), 0.0);
        cache_pair[0].params.insert("rotation".into(), 0.0);
        cache_pair[0].params.insert("phase".into(), 0.0);
        let _cache_route = ForceTurbulenceCacheRouteGuard::new();
        let cache_plan =
            runtime.resolve_effect_chain(&uhd_frame, &cache_pair, false, 32, &cancelled, false)?;
        assert!(cache_plan.prepared[0].prepare_extent.is_some());
        assert!(!cache_plan.prepared[0].fusion_fixed_q34_turbulence);
        assert!(cache_plan.physical_fusions.is_empty());
        Ok(())
    }

    #[test]
    fn exact_four_octave_atlas_route_is_ineligible_for_fusion() {
        let mut values = [0.0f32; MAX_PARAMETERS];
        values[8] = TURBULENCE_CACHE_OCTAVES as f32;
        assert!(use_exact_turbulence_cache_route(3840, 2160, 32, &values));
        // Host admission additionally requires `turbulence_cache_layout.is_none()`;
        // atlas-resolved effects therefore retain their original route.
    }

    #[test]
    fn shipped_wave_terminal_shader_passes_naga_validation() {
        let module = wgpu::naga::front::wgsl::parse_str(WAVE_TERMINAL_SHADER)
            .expect("private Wave terminal shader must parse as WGSL");
        wgpu::naga::valid::Validator::new(
            wgpu::naga::valid::ValidationFlags::all(),
            wgpu::naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("private Wave terminal shader must pass Naga validation");
    }

    #[test]
    fn internal_wave_admission_requires_exact_shipped_manifest_and_source() {
        let manifest =
            serde_json::from_slice::<plugin_api::EffectPluginManifest>(WAVE_MANIFEST).unwrap();
        let plugin = RegisteredPlugin {
            manifest_path: std::path::PathBuf::from("shipped/wave/aetherflow-effect.json"),
            manifest: manifest.clone(),
        };
        assert!(is_exact_shipped_wave(&plugin, WAVE_SHADER));
        assert!(!is_exact_shipped_wave(&plugin, "modified WGSL"));
        let mut modified = plugin;
        modified.manifest.description.push_str(" locally modified");
        assert!(!is_exact_shipped_wave(&modified, WAVE_SHADER));
    }

    #[test]
    fn internal_hue_admission_requires_exact_shipped_manifest_and_source() {
        let manifest =
            serde_json::from_slice::<plugin_api::EffectPluginManifest>(HUE_MANIFEST).unwrap();
        let plugin = RegisteredPlugin {
            manifest_path: std::path::PathBuf::from("shipped/hue/aetherflow-effect.json"),
            manifest: manifest.clone(),
        };
        assert!(is_exact_shipped_hue(&plugin, HUE_SHADER));
        assert!(!is_exact_shipped_hue(&plugin, "modified WGSL"));
        let mut modified = plugin;
        modified.manifest.description.push_str(" locally modified");
        assert!(!is_exact_shipped_hue(&modified, HUE_SHADER));
    }

    struct FusionSettingRestore(bool);

    impl FusionSettingRestore {
        fn capture() -> Result<Self> {
            with_runtime(|runtime| Ok(runtime.turbulence_hue_fusion_enabled)).map(Self)
        }
    }

    impl Drop for FusionSettingRestore {
        fn drop(&mut self) {
            let previous = self.0;
            let _ = with_runtime(|runtime| {
                runtime.turbulence_hue_fusion_enabled = previous;
                Ok(())
            });
        }
    }

    struct TerminalCancelSettingRestore(bool);

    impl TerminalCancelSettingRestore {
        fn capture() -> Self {
            Self(CANCEL_TERMINAL_AFTER_SUBMIT_FOR_TEST.with(std::cell::Cell::get))
        }
    }

    impl Drop for TerminalCancelSettingRestore {
        fn drop(&mut self) {
            CANCEL_TERMINAL_AFTER_SUBMIT_FOR_TEST.with(|value| value.set(self.0));
        }
    }

    struct WaveResultFrameSettingRestore(bool);

    impl WaveResultFrameSettingRestore {
        fn capture() -> Self {
            Self(FORCE_WAVE_RESULT_FRAME_FOR_TEST.with(std::cell::Cell::get))
        }
    }

    impl Drop for WaveResultFrameSettingRestore {
        fn drop(&mut self) {
            FORCE_WAVE_RESULT_FRAME_FOR_TEST.with(|value| value.set(self.0));
        }
    }

    struct FusionPluginRegistryTemp {
        root: std::path::PathBuf,
        _runtime_guard: std::sync::MutexGuard<'static, ()>,
    }

    impl Drop for FusionPluginRegistryTemp {
        fn drop(&mut self) {
            let _ = plugin_api::configure_external_effects(
                self.root.join("empty"),
                std::collections::BTreeSet::new(),
            );
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn enable_fusion_packages_for_test() -> FusionPluginRegistryTemp {
        let runtime_guard = plugin_api::external_runtime_test_guard();
        let root = std::env::temp_dir().join(format!(
            "afs-turbulence-hue-fusion-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        let packages = root.join("packages");
        std::fs::create_dir_all(&packages).expect("create isolated package registry");
        std::fs::create_dir_all(root.join("empty")).expect("create empty reset registry");
        let package_sources = [
            (
                "external-builtin-turbulence",
                "turbulence_noise.wgsl",
                "com.aetherflow.builtin.turbulence-noise",
            ),
            (
                "external-hue",
                "external_hue.wgsl",
                plugin_api::BUILTIN_HUE_ID,
            ),
            (
                "external-levels",
                "levels.wgsl",
                plugin_api::BUILTIN_LEVELS_ID,
            ),
            (
                "external-builtin-chroma-key",
                "chroma_key.wgsl",
                "com.aetherflow.builtin.chroma-key",
            ),
            (
                "external-builtin-particles",
                "particles.wgsl",
                "com.aetherflow.builtin.particles",
            ),
            (
                "external-builtin-wave",
                "wave.wgsl",
                "com.aetherflow.builtin.wave-distort",
            ),
        ];
        let examples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins");
        let mut enabled = std::collections::BTreeSet::new();
        for (directory, shader, id) in package_sources {
            let source = examples.join(directory);
            let destination = packages.join(directory);
            std::fs::create_dir_all(&destination).expect("create isolated GPU package");
            for filename in [plugin_api::MANIFEST_FILE, shader] {
                std::fs::copy(source.join(filename), destination.join(filename))
                    .expect("copy exact shipped GPU package files");
            }
            enabled.insert(id.to_owned());
        }
        let registered = plugin_api::configure_external_effects(&packages, enabled.clone())
            .expect("configure isolated GPU package registry");
        assert_eq!(registered.len(), package_sources.len());
        let active = plugin_api::external_effect_plugins();
        assert_eq!(active.len(), package_sources.len());
        assert!(active
            .iter()
            .all(|(plugin, is_enabled)| { *is_enabled && enabled.contains(&plugin.manifest.id) }));
        FusionPluginRegistryTemp {
            root,
            _runtime_guard: runtime_guard,
        }
    }

    fn enable_ordered_test_packages() -> FusionPluginRegistryTemp {
        let registry = enable_fusion_packages_for_test();
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/plugins/external-contrast");
        let destination = registry.root.join("packages/external-contrast");
        std::fs::create_dir_all(&destination).expect("create isolated Contrast package");
        for filename in [plugin_api::MANIFEST_FILE, "external_contrast.wgsl"] {
            std::fs::copy(source.join(filename), destination.join(filename))
                .expect("copy exact shipped Contrast manifest and shader");
        }
        let mut enabled = plugin_api::external_effect_plugins()
            .into_iter()
            .filter_map(|(plugin, is_enabled)| is_enabled.then_some(plugin.manifest.id))
            .collect::<std::collections::BTreeSet<_>>();
        enabled.insert(plugin_api::BUILTIN_CONTRAST_ID.to_owned());
        let registered =
            plugin_api::configure_external_effects(registry.root.join("packages"), enabled.clone())
                .expect("enable isolated shipped Contrast package for ordered test");
        assert!(registered.iter().any(|plugin| {
            plugin.manifest.id == plugin_api::BUILTIN_CONTRAST_ID
                && enabled.contains(&plugin.manifest.id)
        }));
        registry
    }

    fn enable_copy_test_packages() -> FusionPluginRegistryTemp {
        let registry = enable_fusion_packages_for_test();
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/plugins/external-builtin-blur");
        let destination = registry.root.join("packages/external-builtin-blur");
        std::fs::create_dir_all(&destination).expect("create isolated blur package");
        for filename in [plugin_api::MANIFEST_FILE, "blur.wgsl"] {
            std::fs::copy(source.join(filename), destination.join(filename))
                .expect("copy exact shipped multipass blur package");
        }
        let mut enabled = plugin_api::external_effect_plugins()
            .into_iter()
            .filter_map(|(plugin, is_enabled)| is_enabled.then_some(plugin.manifest.id))
            .collect::<std::collections::BTreeSet<_>>();
        enabled.insert("com.aetherflow.builtin.blur".to_owned());
        let registered =
            plugin_api::configure_external_effects(registry.root.join("packages"), enabled.clone())
                .expect("enable isolated multipass blur package");
        assert!(registered.iter().any(|plugin| {
            plugin.manifest.id == "com.aetherflow.builtin.blur"
                && enabled.contains(&plugin.manifest.id)
        }));
        registry
    }

    fn host_fusion_effects(
        offset_x: f64,
        amount: f64,
        octaves: f64,
        lacunarity: f64,
    ) -> Vec<Effect> {
        let mut turbulence = crate::effects::default_effect(TURBULENCE_NOISE_ID);
        turbulence.amount = amount;
        turbulence.params.insert("scale".into(), 2.0);
        turbulence.params.insert("offset_x".into(), offset_x);
        turbulence.params.insert("offset_y".into(), -7.0);
        turbulence.params.insert("rotation".into(), 13.0);
        turbulence.params.insert("speed".into(), 0.2);
        turbulence.params.insert("phase".into(), -0.3);
        turbulence.params.insert("seed".into(), 7.0);
        turbulence.params.insert("octaves".into(), octaves);
        turbulence.params.insert("lacunarity".into(), lacunarity);
        turbulence.params.insert("persistence".into(), 0.5);
        let mut hue = crate::effects::default_effect(plugin_api::BUILTIN_HUE_ID);
        hue.amount = 16.92421875;
        vec![turbulence, hue]
    }

    fn host_recovery_fusion_effects(amount: f64) -> Vec<Effect> {
        let mut turbulence = crate::effects::default_effect(TURBULENCE_NOISE_ID);
        turbulence.amount = amount;
        turbulence.params.insert("scale".into(), 59.31328125);
        turbulence.params.insert("rotation".into(), 9.18046875);
        turbulence.params.insert("speed".into(), 0.2);
        turbulence.params.insert("seed".into(), 1.0);
        turbulence.params.insert("octaves".into(), 8.0);
        turbulence.params.insert("lacunarity".into(), 2.0);
        turbulence.params.insert("persistence".into(), 0.5);
        let mut hue = crate::effects::default_effect(plugin_api::BUILTIN_HUE_ID);
        hue.amount = 16.92421875;
        vec![turbulence, hue]
    }

    fn host_wave_effect(amount: f64, scale: f64, speed: f64) -> Effect {
        let mut wave = crate::effects::default_effect("com.aetherflow.builtin.wave-distort");
        wave.amount = amount;
        wave.params.insert("scale".into(), scale);
        wave.params.insert("speed".into(), speed);
        wave
    }

    fn host_wave_image(width: u32, height: u32, hdr: bool, time: crate::document::Time) -> Image {
        let pixels = (0..width * height)
            .map(|index| {
                let alpha = match index % 7 {
                    0 => 0.0,
                    1 => 0.25,
                    2 => 0.5,
                    3 => 0.75,
                    _ => 1.0,
                };
                if alpha == 0.0 {
                    [0.0, -0.0, f32::from_bits(1), alpha]
                } else if hdr {
                    [1.5 * alpha, -0.25 * alpha, 2.0 * alpha, alpha]
                } else {
                    [0.75 * alpha, 0.125 * alpha, 0.5 * alpha, alpha]
                }
            })
            .collect();
        Image {
            role: crate::render::ImageRole::Color,
            width,
            height,
            time,
            pixels,
        }
    }

    fn host_fusion_test_image(hdr: bool) -> Image {
        let (width, height) = (23, 15);
        let pixels = (0..width * height)
            .map(|index| {
                let alpha: f32 = match index % 10 {
                    0 => 0.0,
                    1 => 0.25,
                    2 => 0.5,
                    3 => 0.875,
                    4 => 1.0,
                    5 => -0.0,
                    6 => 0.25,
                    7 => 0.5,
                    8 => 0.875,
                    _ => 1.0,
                };
                if index % 13 == 12 {
                    [f32::from_bits(1), -0.0, f32::from_bits(1), alpha.max(0.25)]
                } else if alpha == 0.0 {
                    if alpha.is_sign_negative() {
                        [0.0, -0.0, 0.0, alpha]
                    } else {
                        [f32::from_bits(0x8000_0000), 0.0, -0.0, alpha]
                    }
                } else if hdr {
                    [2.0 * alpha, -0.25 * alpha, 1.5 * alpha, alpha]
                } else {
                    [0.75 * alpha, 0.25 * alpha, 0.5 * alpha, alpha]
                }
            })
            .collect();
        Image {
            role: crate::render::ImageRole::Color,
            width,
            height,
            time: crate::document::Time::new(45, 24).unwrap(),
            pixels,
        }
    }

    fn assert_host_pair_bitwise(
        runtime: &mut Runtime,
        frame: &GpuFrame,
        effects: &[Effect],
        expected_fusions: &[(usize, bool, TurbulencePrecision)],
        build_cache_key: bool,
    ) {
        let hdr = frame.hdr();
        let depth = frame.depth() as u32;
        let input_before = frame.readback_image().unwrap().pixels;
        let not_cancelled = || false;
        runtime.turbulence_hue_fusion_enabled = false;
        let baseline_chain = runtime
            .resolve_effect_chain(frame, effects, hdr, depth, &not_cancelled, build_cache_key)
            .unwrap();
        let baseline_keys = baseline_chain.cache_effects().cloned();
        if expected_fusions
            .iter()
            .any(|(_, _, precision)| *precision == TurbulencePrecision::FixedQ30_34)
        {
            assert!(
                baseline_chain.prepared[0].fusion_fixed_q34_turbulence,
                "integration route must select the fixed-Q34 direct shader"
            );
        }
        let baseline_input_identity = baseline_chain.input_cse_fields();
        assert!(baseline_chain.physical_fusions.is_empty());
        // Turbulence and external Hue are deliberately outside the frame-CSE
        // allowlist. Requesting keys must not fabricate a cache identity.
        assert!(baseline_keys.is_none());
        let (baseline_frame, baseline_report) = runtime
            .dispatch_validated_chain(frame, baseline_chain, &not_cancelled, Instant::now())
            .unwrap();

        runtime.turbulence_hue_fusion_enabled = true;
        let fused_chain = runtime
            .resolve_effect_chain(frame, effects, hdr, depth, &not_cancelled, build_cache_key)
            .unwrap();
        assert_eq!(fused_chain.cache_effects().cloned(), baseline_keys);
        assert_eq!(fused_chain.input_cse_fields(), baseline_input_identity);
        assert_eq!(fused_chain.physical_fusions.len(), expected_fusions.len());
        for (pair, (first_index, zero_alpha_variant, precision)) in
            fused_chain.physical_fusions.iter().zip(expected_fusions)
        {
            assert_eq!(pair.first_index, *first_index);
            assert_eq!(pair.second_index, *first_index + 1);
            assert_eq!(pair.zero_alpha_variant, *zero_alpha_variant);
            assert_eq!(pair.precision, *precision);
        }
        let (fused_frame, fused_report) = runtime
            .dispatch_validated_chain(frame, fused_chain, &not_cancelled, Instant::now())
            .unwrap();
        assert_eq!(baseline_report.effects, fused_report.effects);
        assert_eq!(
            baseline_report.effects,
            effects
                .iter()
                .map(|effect| effect.kind.clone())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            baseline_report.precision_passes,
            fused_report.precision_passes
        );
        assert_eq!(
            fused_report.effect_passes,
            baseline_report.effect_passes - expected_fusions.len() as u32
        );
        let baseline = baseline_frame.readback_image().unwrap();
        let fused = fused_frame.readback_image().unwrap();
        assert_eq!(baseline.pixels.len(), fused.pixels.len());
        for (index, (expected, actual)) in baseline.pixels.iter().zip(&fused.pixels).enumerate() {
            for channel in 0..4 {
                assert_eq!(
                    expected[channel].to_bits(),
                    actual[channel].to_bits(),
                    "host fusion bit mismatch at pixel {index}, channel {channel}, hdr={hdr}"
                );
            }
        }
        let input_after = frame.readback_image().unwrap().pixels;
        assert_eq!(input_before.len(), input_after.len());
        for (before, after) in input_before.iter().zip(&input_after) {
            for channel in 0..4 {
                assert_eq!(before[channel].to_bits(), after[channel].to_bits());
            }
        }
    }

    #[test]
    #[ignore = "requires native GPU backend"]
    fn native_runtime_exact_pair_preserves_regular_and_zero_alpha_selected_variants() {
        let _plugin_registry = enable_fusion_packages_for_test();
        let mut runtime = Runtime::new().expect("native GPU runtime");
        assert!(runtime.turbulence_hue_fusion_enabled);

        // Both regular-direct and selected zero-alpha variants are exercised at
        // 8/16/32-bit API precision. Only 32-bit is admitted to fusion.
        for hdr in [false, true] {
            let regular_input =
                GpuFrame::upload_image(&host_fusion_test_image(hdr), 32, hdr).unwrap();
            for amount in [0.0, 0.625, 1.0] {
                let regular_effects = host_fusion_effects(50_000.0, amount, 8.0, 4.0);
                let regular_values = {
                    let mut values = [0.0; MAX_PARAMETERS];
                    values[0] = amount as f32;
                    values[1] = 2.0;
                    values[2] = 50_000.0;
                    values[3] = -7.0;
                    values[4] = 13.0;
                    values[5] = 0.2;
                    values[6] = -0.3;
                    values[7] = 7.0;
                    values[8] = 8.0;
                    values[9] = 4.0;
                    values[10] = 0.5;
                    values
                };
                assert!(!turbulence_zero_alpha_envelope_safe(
                    23,
                    15,
                    45.0 / 24.0,
                    &regular_values
                ));
                for build_cache_key in [false, true] {
                    assert_host_pair_bitwise(
                        &mut runtime,
                        &regular_input,
                        &regular_effects,
                        &[(0, false, TurbulencePrecision::FixedQ30_34)],
                        build_cache_key,
                    );
                }
            }

            let recovery_input =
                GpuFrame::upload_image(&host_fusion_test_image(hdr), 32, hdr).unwrap();
            let recovery_values = {
                let mut values = [0.0; MAX_PARAMETERS];
                values[0] = 1.0;
                values[1] = 59.313_282;
                values[4] = 9.180_469;
                values[5] = 0.2;
                values[7] = 1.0;
                values[8] = 8.0;
                values[9] = 2.0;
                values[10] = 0.5;
                values
            };
            assert!(turbulence_zero_alpha_envelope_safe(
                23,
                15,
                45.0 / 24.0,
                &recovery_values
            ));
            for amount in [0.0, 0.625, 1.0] {
                let recovery_effects = host_recovery_fusion_effects(amount);
                for build_cache_key in [false, true] {
                    assert_host_pair_bitwise(
                        &mut runtime,
                        &recovery_input,
                        &recovery_effects,
                        &[(0, true, TurbulencePrecision::FixedQ30_34)],
                        build_cache_key,
                    );
                }
            }
        }

        // Preserve the existing semantic CSE key on an unrelated Levels route.
        let control_frame =
            GpuFrame::upload_image(&host_fusion_test_image(true), 32, true).unwrap();
        let levels = vec![crate::effects::default_effect(
            plugin_api::BUILTIN_LEVELS_ID,
        )];
        let not_cancelled = || false;
        runtime.turbulence_hue_fusion_enabled = false;
        let levels_before = runtime
            .resolve_effect_chain(&control_frame, &levels, true, 32, &not_cancelled, true)
            .unwrap();
        let levels_keys = levels_before.cache_effects().cloned();
        assert!(levels_keys.is_some());
        let levels_identity = levels_before.input_cse_fields();
        runtime.turbulence_hue_fusion_enabled = true;
        let levels_after = runtime
            .resolve_effect_chain(&control_frame, &levels, true, 32, &not_cancelled, true)
            .unwrap();
        assert_eq!(levels_after.cache_effects().cloned(), levels_keys);
        assert_eq!(levels_after.input_cse_fields(), levels_identity);
        assert!(levels_after.physical_fusions.is_empty());

        // Cache-atlas eligibility and non-32-bit formats remain unfused.
        let mut four_octave_values = [0.0; MAX_PARAMETERS];
        four_octave_values[8] = TURBULENCE_CACHE_OCTAVES as f32;
        assert!(use_exact_turbulence_cache_route(
            3840,
            2160,
            32,
            &four_octave_values
        ));
        for depth in [8u8, 16u8] {
            let frame =
                GpuFrame::upload_image(&host_fusion_test_image(false), depth, false).unwrap();
            let pair = host_fusion_effects(50_000.0, 0.625, 8.0, 4.0);
            let plan = runtime
                .resolve_effect_chain(&frame, &pair, false, u32::from(depth), &not_cancelled, true)
                .unwrap();
            assert!(plan.physical_fusions.is_empty());
        }

        // A pair on each side of an ordinary multi-stage effect must preserve
        // logical order and source ping-pong semantics.
        let first_pair = host_fusion_effects(50_000.0, 0.0, 8.0, 4.0);
        let second_pair = host_fusion_effects(50_000.0, 0.625, 8.0, 4.0);
        let mut chained = first_pair[..2].to_vec();
        chained.push(crate::effects::default_effect(
            "com.aetherflow.builtin.chroma-key",
        ));
        chained.extend_from_slice(&second_pair[..2]);
        runtime.turbulence_hue_fusion_enabled = true;
        let chained_probe = runtime
            .resolve_effect_chain(&control_frame, &chained, true, 32, &not_cancelled, true)
            .unwrap();
        assert_eq!(chained_probe.physical_fusions.len(), 2);
        assert!(chained_probe.prepared[2].stage_plan.len() > 1);
        drop(chained_probe);
        assert_host_pair_bitwise(
            &mut runtime,
            &control_frame,
            &chained,
            &[
                (0, false, TurbulencePrecision::FixedQ30_34),
                (3, false, TurbulencePrecision::FixedQ30_34),
            ],
            true,
        );

        // Invalid later effects refuse the complete chain before dispatch.
        let mut invalid_later = host_fusion_effects(50_000.0, 0.625, 8.0, 4.0);
        invalid_later.push(crate::effects::default_effect("unknown.invalid.effect"));
        let pipelines_before_invalid = runtime.pipelines.len();
        assert!(runtime
            .resolve_effect_chain(
                &control_frame,
                &invalid_later,
                true,
                32,
                &not_cancelled,
                true,
            )
            .is_err());
        assert_eq!(runtime.pipelines.len(), pipelines_before_invalid);

        // Dispatch cancellation is checked on the opaque validated token too.
        runtime.turbulence_hue_fusion_enabled = true;
        let recovery_effects = host_fusion_effects(50_000.0, 0.625, 8.0, 4.0);
        let validated = runtime
            .resolve_effect_chain(
                &control_frame,
                &recovery_effects,
                true,
                32,
                &not_cancelled,
                true,
            )
            .unwrap();
        let cancelled = || true;
        let cancelled_result =
            runtime.dispatch_validated_chain(&control_frame, validated, &cancelled, Instant::now());
        assert!(cancelled_result.is_err());
    }

    #[test]
    fn uploaded_uniform_words_keep_original_keyer_stage_indices() {
        let values = [0.0; MAX_PARAMETERS];
        let first = effect_uniform_words(1920, 1080, false, 13, 0.5, 0, &values);
        let last = effect_uniform_words(1920, 1080, false, 13, 0.5, 6, &values);
        assert_eq!(first.len(), 264);
        assert_eq!(last.len(), 264);
        assert_eq!(first[5], 0);
        assert_eq!(last[5], 6);
        assert_ne!(first, last);
    }

    #[test]
    #[ignore = "requires native GPU backend; checks malformed target preflight allocates no terminal target resources"]
    fn native_terminal_invalid_target_fails_before_frame_or_terminal_pipeline_allocation() {
        let _plugin_registry = enable_fusion_packages_for_test();
        let _restore_fusion = FusionSettingRestore::capture().unwrap();
        let not_cancelled = || false;
        let hdr = false;
        let input = GpuFrame::upload_image(&host_fusion_test_image(hdr), 32, hdr).unwrap();
        let effects = host_fusion_effects(50_000.0, 0.625, 8.0, 4.0);
        with_runtime(|runtime| {
            runtime.turbulence_hue_fusion_enabled = true;
            Ok(())
        })
        .unwrap();
        let chain =
            resolve_validated_effect_chain(&input, &effects, hdr, 32, &not_cancelled, false)
                .unwrap();
        let context = input.context();
        let backdrop = crate::gpu_compositor::solid_color_source_frame(
            [0.0; 4],
            1.0,
            input.time(),
            32,
            hdr,
            &not_cancelled,
        )
        .unwrap();
        let output = crate::gpu_compositor::solid_color_source_frame(
            [0.0; 4],
            1.0,
            input.time(),
            32,
            hdr,
            &not_cancelled,
        )
        .unwrap();
        let target = TerminalBlendTarget {
            context,
            backdrop: backdrop.texture_arc(),
            output: output.texture_arc(),
            width: input.width(),
            height: input.height(),
            blend_mode: 3,
        };
        let before = with_runtime(|runtime| {
            Ok((
                runtime.frame.is_some(),
                runtime
                    .pipelines
                    .keys()
                    .filter(|key| key.id.starts_with(TURBULENCE_HUE_TERMINAL_PIPELINE_ID))
                    .count(),
            ))
        })
        .unwrap();
        let error = dispatch_resolved_effect_chain_terminal(&input, chain, &target, &not_cancelled)
            .err()
            .expect("invalid target must be rejected");
        assert_eq!(error.code, "GPU_CONTEXT_MISMATCH");
        let after = with_runtime(|runtime| {
            Ok((
                runtime.frame.is_some(),
                runtime
                    .pipelines
                    .keys()
                    .filter(|key| key.id.starts_with(TURBULENCE_HUE_TERMINAL_PIPELINE_ID))
                    .count(),
            ))
        })
        .unwrap();
        assert_eq!(
            after, before,
            "invalid target must be rejected before frame or terminal pipeline allocation"
        );
    }

    #[test]
    #[ignore = "requires native GPU backend; checks exact shipped Wave terminal canvas fusion"]
    fn native_shipped_wave_terminal_matches_separate_wave_and_canvas_blend() -> crate::Result<()> {
        let _plugin_registry = enable_fusion_packages_for_test();
        let _restore_fusion = FusionSettingRestore::capture()?;
        let not_cancelled = || false;
        CANCEL_TERMINAL_AFTER_SUBMIT_FOR_TEST.with(|cancel| cancel.set(false));
        let cse_control_image = host_wave_image(31, 17, false, crate::document::Time::new(1, 2)?);
        let cse_control = GpuFrame::upload_image(&cse_control_image, 32, false)?;
        clear_reports();
        let cse_chain = resolve_validated_effect_chain(
            &cse_control,
            &[host_wave_effect(5.0, 12.0, 0.2)],
            false,
            32,
            &not_cancelled,
            true,
        )?;
        assert!(
            cse_chain.cache_effects().is_none(),
            "Wave remains outside authored shared-frame CSE and must materialize normally"
        );
        let (materialized, report) =
            dispatch_resolved_effect_chain(&cse_control, cse_chain, &not_cancelled)?;
        assert!(!report.terminal_blend_submitted);
        assert_eq!(materialized.width(), 31);
        assert!(take_terminal_fusion_events().is_empty());
        for (width, height) in [(31, 17), (32, 19), (33, 21), (7, 9)] {
            for hdr in [false, true] {
                for time in [
                    crate::document::Time::new(1, 2)?,
                    crate::document::Time::new(17, 24)?,
                ] {
                    for (amount, speed) in [(0.0, 0.2), (12.5, -0.35)] {
                        let source = host_wave_image(width, height, hdr, time);
                        let input = GpuFrame::upload_image(&source, 32, hdr)?;
                        let original = input.readback_image()?.pixels;
                        let backdrop = host_wave_image(width, height, hdr, time);
                        let effects = vec![host_wave_effect(amount, 11.25, speed)];
                        for mode in ["normal", "multiply", "add"] {
                            // Reference uses the unchanged shipped Wave pass followed by the
                            // compositor's unchanged separate blend pass.
                            let (wave_frame, _) =
                                apply_chain_frame(&input, &effects, hdr, 32, &not_cancelled)?;
                            let mut expected =
                                crate::gpu_compositor::GpuCanvas::from_image(&backdrop, 32, hdr)?;
                            expected.blend_frame(&wave_frame, mode, &not_cancelled)?;
                            let expected = expected.finish()?.readback_image()?;

                            clear_reports();
                            let mut actual =
                                crate::gpu_compositor::GpuCanvas::from_image(&backdrop, 32, hdr)?;
                            let report = actual.apply_effect_chain(
                                &input,
                                &effects,
                                mode,
                                &not_cancelled,
                            )?;
                            assert!(
                                report.terminal_blend_submitted,
                                "{width}x{height} HDR={hdr} mode={mode}"
                            );
                            assert!(
                                report.terminal_blend_validated
                                    && report.terminal_blend_device_healthy
                            );
                            assert!(report.terminal_blend_committed);
                            assert_eq!(report.effect_passes, 1);
                            assert_eq!(report.result_copy_bytes, 0);
                            let events = take_terminal_fusion_events();
                            assert_eq!(events.len(), 1);
                            assert_eq!(events[0].precision, "ShippedWaveF32");
                            assert!(!events[0].zero_alpha_variant);
                            assert!(
                                events[0].submitted
                                    && events[0].validation_clean
                                    && events[0].device_healthy
                                    && events[0].canvas_committed
                            );
                            assert_eq!(events[0].logical_result_copy_bytes, 0);
                            let actual = actual.finish()?.readback_image()?;
                            assert_eq!(actual.pixels.len(), expected.pixels.len());
                            for (index, (a, b)) in
                                actual.pixels.iter().zip(&expected.pixels).enumerate()
                            {
                                for channel in 0..4 {
                                    assert_eq!(
                                        a[channel].to_bits(),
                                        b[channel].to_bits(),
                                        "{width}x{height} HDR={hdr} time={time:?} amount={amount} speed={speed} mode={mode} pixel={index} channel={channel}"
                                    );
                                }
                            }
                        }
                        let after = input.readback_image()?.pixels;
                        assert_eq!(
                            after
                                .iter()
                                .map(|p| p.map(f32::to_bits))
                                .collect::<Vec<_>>(),
                            original
                                .iter()
                                .map(|p| p.map(f32::to_bits))
                                .collect::<Vec<_>>(),
                            "Wave terminal route leaves its source texture immutable"
                        );
                    }
                }
            }
        }

        // 8/16-bit canvases keep their existing precision-boundary route.
        let time = crate::document::Time::new(1, 2)?;
        for depth in [8u8, 16u8] {
            let source = host_wave_image(33, 21, false, time);
            let input = GpuFrame::upload_image(&source, depth, false)?;
            let effects = vec![host_wave_effect(8.0, 9.0, -0.2)];
            let (separate, _) =
                apply_chain_frame(&input, &effects, false, u32::from(depth), &not_cancelled)?;
            let backdrop = host_wave_image(33, 21, false, time);
            let mut expected =
                crate::gpu_compositor::GpuCanvas::from_image(&backdrop, depth, false)?;
            expected.blend_frame(&separate, "normal", &not_cancelled)?;
            let expected = expected.finish()?.readback_image()?;
            let mut actual = crate::gpu_compositor::GpuCanvas::from_image(&backdrop, depth, false)?;
            clear_reports();
            let report = actual.apply_effect_chain(&input, &effects, "normal", &not_cancelled)?;
            assert!(
                !report.terminal_blend_submitted,
                "Wave terminal fusion is 32-bpc only"
            );
            assert!(take_terminal_fusion_events().is_empty());
            let actual = actual.finish()?.readback_image()?;
            for (a, b) in actual.pixels.iter().zip(&expected.pixels) {
                for channel in 0..4 {
                    assert_eq!(a[channel].to_bits(), b[channel].to_bits());
                }
            }
        }

        // Prefix effects stay ordered before the terminal Wave. A suffix effect
        // still materializes Wave normally and therefore cannot select this route.
        let time = crate::document::Time::new(1, 2)?;
        let source = host_wave_image(33, 21, true, time);
        let input = GpuFrame::upload_image(&source, 32, true)?;
        let backdrop = host_wave_image(33, 21, true, time);
        let mut prefix = crate::effects::default_effect(plugin_api::BUILTIN_LEVELS_ID);
        prefix.amount = 0.2;
        let prefix_chain = vec![prefix, host_wave_effect(8.0, 9.0, -0.25)];
        let (prefix_frame, _) = apply_chain_frame(&input, &prefix_chain, true, 32, &not_cancelled)?;
        let mut expected = crate::gpu_compositor::GpuCanvas::from_image(&backdrop, 32, true)?;
        expected.blend_frame(&prefix_frame, "normal", &not_cancelled)?;
        let expected = expected.finish()?.readback_image()?;
        let mut actual = crate::gpu_compositor::GpuCanvas::from_image(&backdrop, 32, true)?;
        let report = actual.apply_effect_chain(&input, &prefix_chain, "normal", &not_cancelled)?;
        assert!(report.terminal_blend_committed);
        assert_eq!(
            report.effect_passes, 2,
            "Levels prefix and one terminal Wave dispatch"
        );
        let actual = actual.finish()?.readback_image()?;
        for (a, b) in actual.pixels.iter().zip(&expected.pixels) {
            for channel in 0..4 {
                assert_eq!(a[channel].to_bits(), b[channel].to_bits());
            }
        }

        // Wave is committed as a middle layer, then a later ordinary layer
        // blends over the committed canvas. This checks inactive-target parity
        // across the subsequent compositor dispatch.
        let top = host_wave_image(33, 21, true, time);
        let mut expected_middle =
            crate::gpu_compositor::GpuCanvas::from_image(&backdrop, 32, true)?;
        let (middle_wave, _) = apply_chain_frame(
            &input,
            &[host_wave_effect(8.0, 9.0, 0.2)],
            true,
            32,
            &not_cancelled,
        )?;
        expected_middle.blend_frame(&middle_wave, "normal", &not_cancelled)?;
        let top_frame = GpuFrame::upload_image(&top, 32, true)?;
        expected_middle.blend_frame(&top_frame, "normal", &not_cancelled)?;
        let expected_middle = expected_middle.finish()?.readback_image()?;
        let mut actual_middle = crate::gpu_compositor::GpuCanvas::from_image(&backdrop, 32, true)?;
        clear_reports();
        let middle_report = actual_middle.apply_effect_chain(
            &input,
            &[host_wave_effect(8.0, 9.0, 0.2)],
            "normal",
            &not_cancelled,
        )?;
        assert!(middle_report.terminal_blend_committed);
        actual_middle.blend_frame(&top_frame, "normal", &not_cancelled)?;
        let actual_middle = actual_middle.finish()?.readback_image()?;
        for (a, b) in actual_middle.pixels.iter().zip(&expected_middle.pixels) {
            for channel in 0..4 {
                assert_eq!(a[channel].to_bits(), b[channel].to_bits());
            }
        }

        // The normal affine source/opacity stage remains before Wave. Fusing
        // only the final Wave+canvas step must match the resident two-step path.
        let raw = host_wave_image(9, 7, true, time);
        let raw_frame = GpuFrame::upload_image(&raw, 32, true)?;
        let transformed = crate::gpu_compositor::render_source_layer_frame(
            &raw_frame,
            crate::gpu_compositor::SourceLayerRenderParams {
                width: 33,
                height: 21,
                inverse: [0.75, 0.1, -0.1, 0.75, 0.25, 0.5],
                local_size: [9.0, 7.0],
                opacity: 0.75,
                time,
                depth: 32,
                hdr: true,
                cancelled: &not_cancelled,
            },
        )?;
        let (transformed_wave, _) = apply_chain_frame(
            &transformed,
            &[host_wave_effect(7.0, 12.0, -0.15)],
            true,
            32,
            &not_cancelled,
        )?;
        let mut expected_transform =
            crate::gpu_compositor::GpuCanvas::from_image(&backdrop, 32, true)?;
        expected_transform.blend_frame(&transformed_wave, "add", &not_cancelled)?;
        let expected_transform = expected_transform.finish()?.readback_image()?;
        let mut actual_transform =
            crate::gpu_compositor::GpuCanvas::from_image(&backdrop, 32, true)?;
        clear_reports();
        let transform_report = actual_transform.apply_effect_chain(
            &transformed,
            &[host_wave_effect(7.0, 12.0, -0.15)],
            "add",
            &not_cancelled,
        )?;
        assert!(transform_report.terminal_blend_committed);
        let actual_transform = actual_transform.finish()?.readback_image()?;
        for (a, b) in actual_transform
            .pixels
            .iter()
            .zip(&expected_transform.pixels)
        {
            for channel in 0..4 {
                assert_eq!(a[channel].to_bits(), b[channel].to_bits());
            }
        }

        let suffix_chain = vec![host_wave_effect(8.0, 9.0, 0.2), {
            let mut levels = crate::effects::default_effect(plugin_api::BUILTIN_LEVELS_ID);
            levels.amount = 0.2;
            levels
        }];
        let (suffix_frame, _) = apply_chain_frame(&input, &suffix_chain, true, 32, &not_cancelled)?;
        let mut expected = crate::gpu_compositor::GpuCanvas::from_image(&backdrop, 32, true)?;
        expected.blend_frame(&suffix_frame, "normal", &not_cancelled)?;
        let expected = expected.finish()?.readback_image()?;
        let mut actual = crate::gpu_compositor::GpuCanvas::from_image(&backdrop, 32, true)?;
        clear_reports();
        let report = actual.apply_effect_chain(&input, &suffix_chain, "normal", &not_cancelled)?;
        assert!(!report.terminal_blend_submitted);
        assert!(take_terminal_fusion_events().is_empty());
        let actual = actual.finish()?.readback_image()?;
        for (a, b) in actual.pixels.iter().zip(&expected.pixels) {
            for channel in 0..4 {
                assert_eq!(a[channel].to_bits(), b[channel].to_bits());
            }
        }

        // A negative amount is outside the shipped schema. Keep it a refusal
        // case rather than pretending it is an admitted Wave input.
        let invalid = vec![host_wave_effect(-1.0, 11.25, 0.2)];
        assert!(
            resolve_validated_effect_chain(&input, &invalid, true, 32, &not_cancelled, false)
                .is_err()
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU backend; covers the production Wave layer canvas callsite"]
    fn native_rendered_wave_terminal_preserves_mask_transform_and_later_layer_order(
    ) -> crate::Result<()> {
        let _plugin_registry = enable_fusion_packages_for_test();
        let _restore_fusion = FusionSettingRestore::capture()?;
        let _restore_wave_frame = WaveResultFrameSettingRestore::capture();
        FORCE_WAVE_RESULT_FRAME_FOR_TEST.with(|value| value.set(false));
        let time = crate::document::Time::new(5, 24)?;
        let not_cancelled = || false;
        let mut doc = crate::editor::blank();
        crate::precision::set(&mut doc, 32)?;
        {
            let composition = doc.composition_mut();
            composition.width = 33;
            composition.height = 21;
            let mut bottom = composition.layers[0].clone();
            bottom.size = [33.0, 21.0];
            bottom.position = [0.0, 0.0];
            bottom.color_linear = [0.08, 0.16, 0.24, 1.0];
            composition.layers[0] = bottom.clone();

            let mut wave_layer = bottom.clone();
            wave_layer.id = "wave-terminal-middle".into();
            wave_layer.name = "Wave terminal masked middle".into();
            wave_layer.color_linear = [0.62, 0.24, 0.12, 0.85];
            wave_layer.size = [29.0, 18.0];
            wave_layer.position = [2.0, 1.0];
            wave_layer.transform.rotation = 7.0;
            wave_layer.transform.scale = [0.9, 1.1];
            let mut levels = crate::effects::default_effect(plugin_api::BUILTIN_LEVELS_ID);
            levels.amount = 0.15;
            wave_layer.effects = vec![levels, host_wave_effect(8.0, 9.0, -0.2)];
            wave_layer.masks = vec![crate::document::Mask {
                id: None,
                name: None,
                shape: crate::document::Shape {
                    kind: "rectangle".into(),
                    points: vec![[0.0, 0.0], [26.0, 21.0]],
                },
                inverted: false,
                enabled: true,
                mode: "intersect".into(),
                opacity: 0.8,
                feather: 0.0,
                feather_y: None,
                expansion: 0.0,
            }];
            composition.layer_order.push(wave_layer.id.clone());
            composition.layers.push(wave_layer);

            let mut upper = bottom.clone();
            upper.id = "wave-terminal-upper".into();
            upper.name = "Ordinary layer after Wave".into();
            upper.color_linear = [0.12, 0.48, 0.28, 0.65];
            composition.layer_order.push(upper.id.clone());
            composition.layers.push(upper);
        }
        crate::editor::feature(&mut doc, "shape-masks.v1");
        crate::editor::feature(&mut doc, "image-effects.v1");
        crate::editor::feature(&mut doc, "color-effects.v1");
        crate::editor::feature(&mut doc, "transform-2d.v1");
        doc.validate()?;
        let document_before = serde_json::to_value(&doc).expect("serialize test document");

        for divisor in [1, 2, 4] {
            FORCE_WAVE_RESULT_FRAME_FOR_TEST.with(|value| value.set(true));
            clear_reports();
            let separate =
                crate::render::at_time_gpu_preview_cancelable(&doc, time, divisor, &not_cancelled)?
                    .readback_image()?;
            assert!(
                take_terminal_fusion_events().is_empty(),
                "reference uses separate Wave and canvas blend at divisor={divisor}"
            );

            FORCE_WAVE_RESULT_FRAME_FOR_TEST.with(|value| value.set(false));
            clear_reports();
            let fused =
                crate::render::at_time_gpu_preview_cancelable(&doc, time, divisor, &not_cancelled)?
                    .readback_image()?;
            let events = take_terminal_fusion_events();
            assert_eq!(
                events.len(),
                1,
                "divisor={divisor}: exactly the Wave layer terminal-fuses"
            );
            assert_eq!(events[0].precision, "ShippedWaveF32");
            assert!(
                events[0].submitted
                    && events[0].validation_clean
                    && events[0].device_healthy
                    && events[0].canvas_committed
            );
            assert_eq!(
                [separate.width, separate.height],
                [33_u32.div_ceil(divisor), 21_u32.div_ceil(divisor)]
            );
            assert_eq!(
                [fused.width, fused.height],
                [33_u32.div_ceil(divisor), 21_u32.div_ceil(divisor)]
            );
            assert_eq!(separate.pixels.len(), fused.pixels.len());
            for (index, (a, b)) in separate.pixels.iter().zip(&fused.pixels).enumerate() {
                for channel in 0..4 {
                    assert_eq!(
                        a[channel].to_bits(),
                        b[channel].to_bits(),
                        "production divisor={divisor} pixel={index} channel={channel}"
                    );
                }
            }
        }
        assert_eq!(
            serde_json::to_value(&doc).expect("serialize document for immutability check"),
            document_before,
            "rendering must not mutate the authored project"
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU backend; checks invalid Wave terminal target preflight"]
    fn native_shipped_wave_invalid_target_fails_before_pipeline_allocation() -> crate::Result<()> {
        let _plugin_registry = enable_fusion_packages_for_test();
        let not_cancelled = || false;
        let input = GpuFrame::upload_image(
            &host_wave_image(33, 21, false, crate::document::Time::new(1, 2)?),
            32,
            false,
        )?;
        let effects = vec![host_wave_effect(8.0, 9.0, 0.2)];
        let chain =
            resolve_validated_effect_chain(&input, &effects, false, 32, &not_cancelled, false)?;
        let target = TerminalBlendTarget {
            context: input.context(),
            backdrop: input.texture_arc(),
            output: input.texture_arc(),
            width: input.width(),
            height: input.height(),
            blend_mode: 3,
        };
        let before = with_runtime(|runtime| {
            Ok((
                runtime.frame.is_some(),
                runtime
                    .pipelines
                    .keys()
                    .filter(|key| key.id == WAVE_TERMINAL_PIPELINE_ID)
                    .count(),
            ))
        })?;
        let failure =
            dispatch_resolved_effect_chain_terminal(&input, chain, &target, &not_cancelled)
                .err()
                .expect("unsupported Wave terminal mode must be refused");
        assert_eq!(failure.code, "GPU_CONTEXT_MISMATCH");
        let after = with_runtime(|runtime| {
            Ok((
                runtime.frame.is_some(),
                runtime
                    .pipelines
                    .keys()
                    .filter(|key| key.id == WAVE_TERMINAL_PIPELINE_ID)
                    .count(),
            ))
        })?;
        assert_eq!(
            after, before,
            "invalid target must fail before frame or pipeline allocation"
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU backend; checks every Wave target refusal before allocation"]
    fn native_shipped_wave_invalid_target_matrix_refuses_before_allocation_and_recovers(
    ) -> crate::Result<()> {
        let _plugin_registry = enable_fusion_packages_for_test();
        let not_cancelled = || false;
        let time = crate::document::Time::new(1, 2)?;
        let input = GpuFrame::upload_image(&host_wave_image(33, 21, false, time), 32, false)?;
        let backdrop_frame =
            GpuFrame::upload_image(&host_wave_image(33, 21, false, time), 32, false)?;
        let output_frame =
            GpuFrame::upload_image(&host_wave_image(33, 21, false, time), 32, false)?;
        let context = input.context();
        let backdrop = backdrop_frame.texture_arc();
        let output = output_frame.texture_arc();
        let texture = |ctx: &crate::gpu_context::GpuContext,
                       width,
                       height,
                       format,
                       usage,
                       label: &'static str| {
            std::sync::Arc::new(ctx.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            }))
        };
        let valid_usage = wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST;
        let wrong_extent = texture(
            &context,
            32,
            21,
            wgpu::TextureFormat::Rgba32Float,
            valid_usage,
            "wave wrong extent",
        );
        let no_texture_binding = texture(
            &context,
            33,
            21,
            wgpu::TextureFormat::Rgba32Float,
            wgpu::TextureUsages::COPY_SRC,
            "wave missing sampled usage",
        );
        let no_storage = texture(
            &context,
            33,
            21,
            wgpu::TextureFormat::Rgba32Float,
            wgpu::TextureUsages::TEXTURE_BINDING,
            "wave missing storage usage",
        );
        let wrong_format = texture(
            &context,
            33,
            21,
            wgpu::TextureFormat::Rgba8Unorm,
            valid_usage,
            "wave wrong format",
        );
        let foreign_context = crate::gpu_context::GpuContext::standalone()
            .map_err(|message| crate::error("GPU_CONTEXT", "wave-test", &message))?;
        let foreign_backdrop = crate::gpu_frame::create_frame_texture(
            &foreign_context,
            33,
            21,
            "foreign Wave backdrop",
        );
        let foreign_output =
            crate::gpu_frame::create_frame_texture(&foreign_context, 33, 21, "foreign Wave output");
        let foreign_backdrop = std::sync::Arc::new(foreign_backdrop);
        let foreign_output = std::sync::Arc::new(foreign_output);
        let target = |target_context: std::sync::Arc<crate::gpu_context::GpuContext>,
                      target_backdrop: std::sync::Arc<wgpu::Texture>,
                      target_output: std::sync::Arc<wgpu::Texture>,
                      width,
                      height,
                      blend_mode| TerminalBlendTarget {
            context: target_context,
            backdrop: target_backdrop,
            output: target_output,
            width,
            height,
            blend_mode,
        };
        let bad_targets = vec![
            (
                "wrong metadata extent",
                target(context.clone(), backdrop.clone(), output.clone(), 32, 21, 0),
            ),
            (
                "wrong texture extent",
                target(context.clone(), wrong_extent, output.clone(), 33, 21, 0),
            ),
            (
                "wrong texture format",
                target(context.clone(), wrong_format, output.clone(), 33, 21, 0),
            ),
            (
                "backdrop lacks texture binding",
                target(
                    context.clone(),
                    no_texture_binding,
                    output.clone(),
                    33,
                    21,
                    0,
                ),
            ),
            (
                "output lacks storage binding",
                target(context.clone(), backdrop.clone(), no_storage, 33, 21, 0),
            ),
            (
                "backdrop output alias",
                target(
                    context.clone(),
                    backdrop.clone(),
                    backdrop.clone(),
                    33,
                    21,
                    0,
                ),
            ),
            (
                "backdrop input alias",
                target(
                    context.clone(),
                    input.texture_arc(),
                    output.clone(),
                    33,
                    21,
                    0,
                ),
            ),
            (
                "output input alias",
                target(
                    context.clone(),
                    backdrop.clone(),
                    input.texture_arc(),
                    33,
                    21,
                    0,
                ),
            ),
            (
                "foreign target context",
                target(
                    foreign_context.clone(),
                    foreign_backdrop,
                    foreign_output,
                    33,
                    21,
                    0,
                ),
            ),
            (
                "unsupported blend code",
                target(context.clone(), backdrop.clone(), output.clone(), 33, 21, 3),
            ),
        ];
        let effects = vec![host_wave_effect(8.0, 9.0, 0.2)];
        for (label, bad_target) in bad_targets {
            let chain =
                resolve_validated_effect_chain(&input, &effects, false, 32, &not_cancelled, false)?;
            let before = with_runtime(|runtime| {
                Ok((
                    runtime.frame.is_some(),
                    runtime
                        .pipelines
                        .keys()
                        .filter(|key| key.id == WAVE_TERMINAL_PIPELINE_ID)
                        .count(),
                ))
            })?;
            let error =
                dispatch_resolved_effect_chain_terminal(&input, chain, &bad_target, &not_cancelled)
                    .err()
                    .expect(label);
            assert_eq!(error.code, "GPU_CONTEXT_MISMATCH", "{label}");
            let after = with_runtime(|runtime| {
                Ok((
                    runtime.frame.is_some(),
                    runtime
                        .pipelines
                        .keys()
                        .filter(|key| key.id == WAVE_TERMINAL_PIPELINE_ID)
                        .count(),
                ))
            })?;
            assert_eq!(
                after, before,
                "{label} must be rejected before frame or Wave pipeline allocation"
            );
        }

        // Canvas depth and HDR are caller-owned target invariants; reject both
        // mismatches before dispatch, then prove a valid target still succeeds.
        for (depth, hdr, label) in [(16, false, "depth mismatch"), (32, true, "HDR mismatch")] {
            let mut canvas = crate::gpu_compositor::GpuCanvas::from_image(
                &host_wave_image(33, 21, hdr, time),
                depth,
                hdr,
            )?;
            let before = with_runtime(|runtime| {
                Ok((
                    runtime.frame.is_some(),
                    runtime
                        .pipelines
                        .keys()
                        .filter(|key| key.id == WAVE_TERMINAL_PIPELINE_ID)
                        .count(),
                ))
            })?;
            assert!(
                canvas
                    .apply_effect_chain(&input, &effects, "normal", &not_cancelled)
                    .is_err(),
                "{label}"
            );
            let after = with_runtime(|runtime| {
                Ok((
                    runtime.frame.is_some(),
                    runtime
                        .pipelines
                        .keys()
                        .filter(|key| key.id == WAVE_TERMINAL_PIPELINE_ID)
                        .count(),
                ))
            })?;
            assert_eq!(after, before, "{label} must be rejected before dispatch");
        }

        let mut canvas = crate::gpu_compositor::GpuCanvas::from_image(
            &host_wave_image(33, 21, false, time),
            32,
            false,
        )?;
        clear_reports();
        let report = canvas.apply_effect_chain(&input, &effects, "normal", &not_cancelled)?;
        assert!(report.terminal_blend_submitted && report.terminal_blend_validated);
        assert!(report.terminal_blend_device_healthy && report.terminal_blend_committed);
        assert_eq!(take_terminal_fusion_events().len(), 1);

        // Screen is a supported generic canvas blend mode. Wave terminal fusion
        // deliberately declines it, so compare the ordinary resident Wave
        // result plus the existing screen blend against the canvas API.
        let source_before = input.readback_image()?.pixels;
        let (separate, separate_report) =
            apply_chain_frame(&input, &effects, false, 32, &not_cancelled)?;
        assert_eq!(separate_report.effect_passes, 1);
        let backdrop_image = host_wave_image(33, 21, false, time);
        let mut expected_canvas =
            crate::gpu_compositor::GpuCanvas::from_image(&backdrop_image, 32, false)?;
        expected_canvas.blend_frame(&separate, "screen", &not_cancelled)?;
        let expected = expected_canvas.finish()?.readback_image()?;

        clear_reports();
        let mut screen_canvas =
            crate::gpu_compositor::GpuCanvas::from_image(&backdrop_image, 32, false)?;
        let screen_report =
            screen_canvas.apply_effect_chain(&input, &effects, "screen", &not_cancelled)?;
        assert!(!screen_report.terminal_blend_submitted);
        assert!(!screen_report.terminal_blend_committed);
        assert_eq!(screen_report.result_copy_bytes, 0);
        assert_eq!(screen_report.effect_passes, 1);
        assert!(take_terminal_fusion_events().is_empty());
        let actual = screen_canvas.finish()?.readback_image()?;
        assert_eq!(actual.pixels.len(), expected.pixels.len());
        for (index, (actual, expected)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
            for channel in 0..4 {
                assert_eq!(
                    actual[channel].to_bits(),
                    expected[channel].to_bits(),
                    "screen fallback pixel={index} channel={channel}"
                );
            }
        }
        let source_after = input.readback_image()?.pixels;
        assert_eq!(
            source_after
                .iter()
                .map(|pixel| pixel.map(f32::to_bits))
                .collect::<Vec<_>>(),
            source_before
                .iter()
                .map(|pixel| pixel.map(f32::to_bits))
                .collect::<Vec<_>>(),
            "screen fallback keeps Wave input immutable"
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires host Metal GPU; compares the actual Recovery nested Wave graph sink at Full/Half/Quarter"]
    fn native_recovery_nested_graph_wave_writes_parent_canvas_bit_exactly() -> crate::Result<()> {
        let _plugin_registry = enable_fusion_packages_for_test();
        let _restore_wave = WaveResultFrameSettingRestore::capture();
        struct GraphSinkRestore(bool);
        impl Drop for GraphSinkRestore {
            fn drop(&mut self) {
                crate::render::set_nested_graph_wave_frame_for_test(self.0);
            }
        }
        let _restore_graph_sink =
            GraphSinkRestore(crate::render::set_nested_graph_wave_frame_for_test(false));
        let _restore_fusion = FusionSettingRestore::capture()?;
        with_runtime(|runtime| {
            runtime.turbulence_hue_fusion_enabled = true;
            Ok(())
        })?;
        let doc = crate::storage::parse_project(include_bytes!(
            "../fixtures/Firstmotionstudy-recovery.afp"
        ))?;
        doc.validate()?;
        let before = doc.serialize()?;
        let time = crate::document::Time::new(19, 12)?;
        let not_cancelled = || false;
        for divisor in [1, 2, 4] {
            crate::render::set_nested_graph_wave_frame_for_test(true);
            FORCE_WAVE_RESULT_FRAME_FOR_TEST.with(|value| value.set(true));
            clear_reports();
            let separate =
                crate::render::at_time_gpu_preview_cancelable(&doc, time, divisor, &not_cancelled)?
                    .readback_image()?;
            let separate_wave_events = take_terminal_fusion_events()
                .into_iter()
                .filter(|event| event.precision == "ShippedWaveF32")
                .count();
            assert_eq!(
                separate_wave_events, 0,
                "ordinary Recovery graph Wave path at divisor={divisor}"
            );

            crate::render::set_nested_graph_wave_frame_for_test(false);
            FORCE_WAVE_RESULT_FRAME_FOR_TEST.with(|value| value.set(false));
            clear_reports();
            let fused =
                crate::render::at_time_gpu_preview_cancelable(&doc, time, divisor, &not_cancelled)?
                    .readback_image()?;
            let wave_events = take_terminal_fusion_events()
                .into_iter()
                .filter(|event| event.precision == "ShippedWaveF32")
                .collect::<Vec<_>>();
            assert_eq!(
                wave_events.len(),
                1,
                "Recovery graph output Wave must reach the parent canvas at divisor={divisor}"
            );
            assert!(
                wave_events[0].submitted
                    && wave_events[0].validation_clean
                    && wave_events[0].device_healthy
                    && wave_events[0].canvas_committed
            );
            assert_eq!(
                [fused.width, fused.height],
                [640_u32.div_ceil(divisor), 360_u32.div_ceil(divisor)]
            );
            assert_eq!(
                [separate.width, separate.height],
                [fused.width, fused.height]
            );
            assert_eq!(separate.pixels.len(), fused.pixels.len());
            for (index, (a, b)) in separate.pixels.iter().zip(&fused.pixels).enumerate() {
                for channel in 0..4 {
                    assert_eq!(
                        a[channel].to_bits(),
                        b[channel].to_bits(),
                        "Recovery graph divisor={divisor} pixel={index} channel={channel}"
                    );
                }
            }
            assert_eq!(
                doc.serialize()?,
                before,
                "rendering must not mutate the Recovery source document"
            );
        }

        // A cancelled request must not dispatch or publish the graph sink.
        let cancelled = || true;
        clear_reports();
        crate::render::set_nested_graph_wave_frame_for_test(false);
        FORCE_WAVE_RESULT_FRAME_FOR_TEST.with(|value| value.set(false));
        let error = crate::render::at_time_gpu_preview_cancelable(&doc, time, 1, &cancelled)
            .err()
            .expect("pre-cancelled Recovery render must refuse publication");
        assert_eq!(error.code, "RENDER_SUPERSEDED");
        assert!(take_terminal_fusion_events().is_empty());

        // Late cancellation happens after validated submission; preserve that
        // telemetry while refusing to commit the inactive canvas.
        let _restore_cancel = TerminalCancelSettingRestore::capture();
        // Isolate Wave as the first terminal operation: the Recovery red-layer
        // Q34 pair would otherwise consume the injected post-submit cancel.
        with_runtime(|runtime| {
            runtime.turbulence_hue_fusion_enabled = false;
            Ok(())
        })?;
        // Remove the red layer's Turbulence/Hue pair only from a clone for this
        // isolated late-cancel probe. The Recovery node-graph Wave remains the
        // first terminal dispatch, so the injected cancellation is attributed
        // to Wave rather than to an earlier layer effect. The parity matrix above
        // continues to use the unchanged original project with Q fusion enabled.
        let mut late_cancel_doc = doc.clone();
        let red_layer = late_cancel_doc
            .composition_mut()
            .layers
            .iter_mut()
            .find(|layer| layer.id == "solid-red")
            .expect("Recovery red layer exists");
        red_layer.effects.clear();
        assert!(red_layer.effects.is_empty());
        let late_cancel_before = late_cancel_doc.serialize()?;
        CANCEL_TERMINAL_AFTER_SUBMIT_FOR_TEST.with(|cancel| cancel.set(true));
        clear_reports();
        let error = crate::render::at_time_gpu_preview_cancelable(
            &late_cancel_doc,
            time,
            1,
            &not_cancelled,
        )
        .err()
        .expect("late-cancelled Recovery render must not publish");
        assert_eq!(error.code, "RENDER_SUPERSEDED");
        let events = take_terminal_fusion_events()
            .into_iter()
            .filter(|event| event.precision == "ShippedWaveF32")
            .collect::<Vec<_>>();
        assert_eq!(events.len(), 1);
        assert!(events[0].submitted && events[0].validation_clean && events[0].device_healthy);
        assert!(!events[0].canvas_committed);
        assert_eq!(late_cancel_doc.serialize()?, late_cancel_before);
        assert_eq!(doc.serialize()?, before);
        Ok(())
    }

    #[test]
    #[ignore = "requires host Metal GPU; verifies post-stage, motion-blur, and odd-target guards refuse the nested graph sink"]
    fn native_recovery_nested_graph_wave_sink_refuses_parent_post_stages() -> crate::Result<()> {
        let _plugin_registry = enable_fusion_packages_for_test();
        let _restore_wave = WaveResultFrameSettingRestore::capture();
        struct GraphSinkRestore(bool);
        impl Drop for GraphSinkRestore {
            fn drop(&mut self) {
                crate::render::set_nested_graph_wave_frame_for_test(self.0);
            }
        }
        let _restore_graph_sink =
            GraphSinkRestore(crate::render::set_nested_graph_wave_frame_for_test(false));
        let not_cancelled = || false;
        let time = crate::document::Time::new(19, 12)?;
        FORCE_WAVE_RESULT_FRAME_FOR_TEST.with(|value| value.set(false));
        let base = crate::storage::parse_project(include_bytes!(
            "../fixtures/Firstmotionstudy-recovery.afp"
        ))?;
        base.validate()?;
        for case in [
            "nonidentity-affine",
            "opacity",
            "mask",
            "matte",
            "odd-half-extent",
            "child-motion-blur",
            "parent-motion-blur",
            "parent-temporal-context",
        ] {
            let mut doc = base.clone();
            match case {
                "nonidentity-affine" => {
                    doc.compositions
                        .iter_mut()
                        .find(|composition| composition.id == "comp-001")
                        .and_then(|composition| {
                            composition
                                .layers
                                .iter_mut()
                                .find(|layer| layer.id == "solid-5")
                        })
                        .expect("Recovery parent nested layer exists")
                        .transform
                        .rotation = 1.0;
                }
                "opacity" => {
                    doc.compositions
                        .iter_mut()
                        .find(|composition| composition.id == "comp-001")
                        .and_then(|composition| {
                            composition
                                .layers
                                .iter_mut()
                                .find(|layer| layer.id == "solid-5")
                        })
                        .expect("Recovery parent nested layer exists")
                        .opacity = 0.5;
                }
                "mask" => {
                    crate::editor::feature(&mut doc, "shape-masks.v1");
                    let parent = doc
                        .compositions
                        .iter_mut()
                        .find(|composition| composition.id == "comp-001")
                        .and_then(|composition| {
                            composition
                                .layers
                                .iter_mut()
                                .find(|layer| layer.id == "solid-5")
                        })
                        .expect("Recovery parent nested layer exists");
                    parent.masks.push(crate::document::Mask {
                        id: None,
                        name: None,
                        shape: crate::document::Shape {
                            kind: "rectangle".into(),
                            points: vec![[0.0, 0.0], [640.0, 360.0]],
                        },
                        inverted: false,
                        enabled: true,
                        mode: "intersect".into(),
                        opacity: 1.0,
                        feather: 0.0,
                        feather_y: None,
                        expansion: 0.0,
                    });
                }
                "odd-half-extent" => {
                    let parent = doc
                        .compositions
                        .iter_mut()
                        .find(|composition| composition.id == "comp-001")
                        .expect("Recovery parent composition exists");
                    parent.width = 641;
                    let parent_layer = parent
                        .layers
                        .iter_mut()
                        .find(|layer| layer.id == "solid-5")
                        .expect("Recovery parent nested layer exists");
                    parent_layer.size = [641.0, 360.0];
                    let child = doc
                        .compositions
                        .iter_mut()
                        .find(|composition| composition.id == "solid-3")
                        .expect("Recovery child composition exists");
                    child.width = 641;
                }
                "child-motion-blur" => {
                    crate::editor::feature(&mut doc, "motion-blur.v1");
                    let child = doc
                        .compositions
                        .iter_mut()
                        .find(|composition| composition.id == "solid-3")
                        .expect("Recovery child composition exists");
                    child.motion_blur.enabled = true;
                    child.motion_blur.samples = 2;
                    child
                        .layers
                        .iter_mut()
                        .find(|layer| layer.id == "solid-4")
                        .expect("Recovery child source layer exists")
                        .motion_blur = true;
                }
                "parent-motion-blur" => {
                    crate::editor::feature(&mut doc, "motion-blur.v1");
                    let parent = doc
                        .compositions
                        .iter_mut()
                        .find(|composition| composition.id == "comp-001")
                        .expect("Recovery parent composition exists");
                    parent.motion_blur.enabled = true;
                    parent.motion_blur.samples = 2;
                    parent
                        .layers
                        .iter_mut()
                        .find(|layer| layer.id == "solid-5")
                        .expect("Recovery parent nested layer exists")
                        .motion_blur = true;
                }
                "parent-temporal-context" => {
                    let parent_layer = doc
                        .compositions
                        .iter_mut()
                        .find(|composition| composition.id == "comp-001")
                        .and_then(|composition| {
                            composition
                                .layers
                                .iter_mut()
                                .find(|layer| layer.id == "solid-5")
                        })
                        .expect("Recovery parent nested layer exists");
                    parent_layer.render_time = Some(time);
                }
                "matte" => {
                    crate::editor::feature(&mut doc, "blend-mattes.v1");
                    let parent = doc
                        .compositions
                        .iter_mut()
                        .find(|composition| composition.id == "comp-001")
                        .and_then(|composition| {
                            composition
                                .layers
                                .iter_mut()
                                .find(|layer| layer.id == "solid-5")
                        })
                        .expect("Recovery parent nested layer exists");
                    parent.matte = Some(crate::document::TrackMatte {
                        layer: "solid-blue".into(),
                        mode: "alpha".into(),
                    });
                }
                _ => unreachable!(),
            }
            doc.validate()?;
            clear_reports();
            let divisor = if case == "odd-half-extent" { 2 } else { 1 };
            let _ =
                crate::render::at_time_gpu_preview_cancelable(&doc, time, divisor, &not_cancelled)?;
            let wave_events = take_terminal_fusion_events()
                .into_iter()
                .filter(|event| event.precision == "ShippedWaveF32")
                .count();
            assert_eq!(
                wave_events, 0,
                "parent {case} must keep the graph result materialized"
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires host Metal GPU; verifies noncanonical Wave source falls back to ordinary GPU rendering"]
    fn native_recovery_graph_modified_wave_source_uses_ordinary_gpu_fallback() -> crate::Result<()>
    {
        let registry = enable_fusion_packages_for_test();
        let _restore_wave = WaveResultFrameSettingRestore::capture();
        struct GraphSinkRestore(bool);
        impl Drop for GraphSinkRestore {
            fn drop(&mut self) {
                crate::render::set_nested_graph_wave_frame_for_test(self.0);
            }
        }
        let _restore_graph_sink =
            GraphSinkRestore(crate::render::set_nested_graph_wave_frame_for_test(false));
        let shader_path = registry
            .root
            .join("packages/external-builtin-wave/wave.wgsl");
        let mut shader = std::fs::read(&shader_path).expect("read isolated Wave source");
        shader.extend_from_slice(b"\n// source identity differs; behavior is unchanged\n");
        std::fs::write(&shader_path, shader).expect("change isolated Wave source identity");
        let enabled = plugin_api::external_effect_plugins()
            .into_iter()
            .filter_map(|(plugin, is_enabled)| is_enabled.then_some(plugin.manifest.id))
            .collect::<std::collections::BTreeSet<_>>();
        plugin_api::configure_external_effects(registry.root.join("packages"), enabled)
            .map_err(|error| crate::error("PLUGIN_REGISTRY_ERROR", "test", &error.to_string()))?;

        let doc = crate::storage::parse_project(include_bytes!(
            "../fixtures/Firstmotionstudy-recovery.afp"
        ))?;
        doc.validate()?;
        let before = doc.serialize()?;
        let time = crate::document::Time::new(19, 12)?;
        let not_cancelled = || false;
        crate::render::set_nested_graph_wave_frame_for_test(true);
        FORCE_WAVE_RESULT_FRAME_FOR_TEST.with(|value| value.set(true));
        clear_reports();
        let baseline =
            crate::render::at_time_gpu_preview_cancelable(&doc, time, 1, &not_cancelled)?
                .readback_image()?;
        assert!(take_terminal_fusion_events()
            .iter()
            .all(|event| event.precision != "ShippedWaveF32"));

        crate::render::set_nested_graph_wave_frame_for_test(false);
        FORCE_WAVE_RESULT_FRAME_FOR_TEST.with(|value| value.set(false));
        clear_reports();
        let fallback =
            crate::render::at_time_gpu_preview_cancelable(&doc, time, 1, &not_cancelled)?
                .readback_image()?;
        assert!(take_terminal_fusion_events()
            .iter()
            .all(|event| event.precision != "ShippedWaveF32"));
        assert_eq!(baseline.pixels.len(), fallback.pixels.len());
        for (index, (expected, actual)) in baseline.pixels.iter().zip(&fallback.pixels).enumerate()
        {
            assert_eq!(
                expected.map(f32::to_bits),
                actual.map(f32::to_bits),
                "modified Wave fallback pixel {index}"
            );
        }
        assert_eq!(doc.serialize()?, before);
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU backend; checks Wave terminal cancellation and no-commit behavior"]
    fn native_shipped_wave_terminal_cancellation_preserves_canvas() -> crate::Result<()> {
        let _plugin_registry = enable_fusion_packages_for_test();
        let _restore_fusion = FusionSettingRestore::capture()?;
        let _restore_cancel = TerminalCancelSettingRestore::capture();
        let time = crate::document::Time::new(1, 2)?;
        let input = GpuFrame::upload_image(&host_wave_image(33, 21, false, time), 32, false)?;
        let effects = vec![host_wave_effect(8.0, 9.0, 0.2)];
        let not_cancelled = || false;
        let cancelled = || true;
        for late in [false, true] {
            let mut canvas = crate::gpu_compositor::GpuCanvas::from_image(
                &host_wave_image(33, 21, false, time),
                32,
                false,
            )?;
            let before = canvas.snapshot_for_scene()?.readback_image()?.pixels;
            clear_reports();
            if late {
                CANCEL_TERMINAL_AFTER_SUBMIT_FOR_TEST.with(|cancel| cancel.set(true));
            }
            let cancellation: &dyn Fn() -> bool = if late { &not_cancelled } else { &cancelled };
            let error = canvas
                .apply_effect_chain(&input, &effects, "normal", cancellation)
                .unwrap_err();
            assert_eq!(error.code, "RENDER_SUPERSEDED");
            let events = take_terminal_fusion_events();
            if late {
                assert_eq!(events.len(), 1);
                assert!(
                    events[0].submitted && events[0].validation_clean && events[0].device_healthy
                );
                assert!(!events[0].canvas_committed);
            } else {
                assert!(events.is_empty());
            }
            let after = canvas.snapshot_for_scene()?.readback_image()?.pixels;
            assert_eq!(
                before
                    .iter()
                    .map(|p| p.map(f32::to_bits))
                    .collect::<Vec<_>>(),
                after
                    .iter()
                    .map(|p| p.map(f32::to_bits))
                    .collect::<Vec<_>>()
            );
        }
        CANCEL_TERMINAL_AFTER_SUBMIT_FOR_TEST.with(|cancel| cancel.set(false));
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU backend; checks post-submit cancellation preserves canvas parity"]
    fn native_terminal_late_cancel_records_submission_without_canvas_commit() {
        let _plugin_registry = enable_fusion_packages_for_test();
        let _restore_fusion = FusionSettingRestore::capture().unwrap();
        clear_reports();
        let not_cancelled = || false;
        let image = host_fusion_test_image(false);
        let input = GpuFrame::upload_image(&image, 32, false).unwrap();
        let effects = host_fusion_effects(50_000.0, 0.625, 8.0, 4.0);
        let mut canvas =
            crate::gpu_compositor::GpuCanvas::from_image(&host_fusion_test_image(false), 32, false)
                .unwrap();
        let before = canvas
            .snapshot_for_scene()
            .unwrap()
            .readback_image()
            .unwrap()
            .pixels;
        with_runtime(|runtime| {
            runtime.turbulence_hue_fusion_enabled = true;
            Ok(())
        })
        .unwrap();
        CANCEL_TERMINAL_AFTER_SUBMIT_FOR_TEST.with(|cancel| cancel.set(true));
        let error = canvas
            .apply_effect_chain(&input, &effects, "normal", &not_cancelled)
            .unwrap_err();
        assert_eq!(
            error.code, "RENDER_SUPERSEDED",
            "unexpected terminal dispatch failure: {error:?}"
        );
        let events = take_terminal_fusion_events();
        let event = events.last().expect("terminal event");
        assert!(event.submitted && event.validation_clean && event.device_healthy);
        assert!(
            !event.canvas_committed,
            "submitted work is not reported committed after cancellation"
        );
        assert_eq!(
            canvas
                .snapshot_for_scene()
                .unwrap()
                .readback_image()
                .unwrap()
                .pixels,
            before
        );
    }

    #[test]
    #[ignore = "requires native GPU backend; exercises ordinary composition and selected-preview terminal routing"]
    fn native_terminal_route_matches_nonterminal_gpu_for_ordered_masked_prefix_composition(
    ) -> crate::Result<()> {
        let _plugin_registry = enable_fusion_packages_for_test();
        let _restore_fusion = FusionSettingRestore::capture()?;
        let not_cancelled = || false;
        let time = crate::document::Time::new(1, 2)?;
        let mut doc = crate::editor::blank();
        {
            let composition = doc.composition_mut();
            composition.width = 48;
            composition.height = 32;
            let mut bottom = composition.layers[0].clone();
            bottom.size = [48.0, 32.0];
            bottom.position = [0.0, 0.0];
            bottom.color_linear = [0.08, 0.16, 0.24, 1.0];
            composition.layers[0] = bottom.clone();
            let mut terminal_layer = bottom.clone();
            terminal_layer.id = "terminal-route-middle".into();
            terminal_layer.name = "Terminal route masked middle".into();
            terminal_layer.color_linear = [0.62, 0.24, 0.12, 0.85];
            let terminal = terminal_layer.id.clone();
            composition.layers.push(terminal_layer);
            composition.layer_order.push(terminal.clone());
            let layer = composition
                .layers
                .iter_mut()
                .find(|layer| layer.id == terminal)
                .unwrap();
            let mut levels = crate::effects::default_effect(plugin_api::BUILTIN_LEVELS_ID);
            levels.amount = 0.25;
            layer.effects = vec![levels];
            let mut pair = host_recovery_fusion_effects(0.73);
            layer.effects.append(&mut pair);
            layer.masks = vec![crate::document::Mask {
                id: None,
                name: None,
                shape: crate::document::Shape {
                    kind: "rectangle".into(),
                    points: vec![[0.0, 0.0], [37.0, 32.0]],
                },
                inverted: false,
                enabled: true,
                mode: "intersect".into(),
                opacity: 0.8,
                feather: 0.0,
                feather_y: None,
                expansion: 0.0,
            }];
            let mut top = composition.layers[0].clone();
            top.id = "terminal-route-top".into();
            top.name = "Terminal route top matte".into();
            top.color_linear = [0.18, 0.58, 0.34, 0.7];
            top.matte = Some(crate::document::TrackMatte {
                layer: composition.layers[0].id.clone(),
                mode: "alpha".into(),
            });
            composition.layers.push(top.clone());
            composition.layer_order.push(top.id);
            crate::editor::feature(&mut doc, "shape-masks.v1");
            crate::editor::feature(&mut doc, "blend-mattes.v1");
            crate::editor::feature(&mut doc, "image-effects.v1");
            crate::editor::feature(&mut doc, "color-effects.v1");
        }
        doc.validate()?;
        let selected = doc.composition().layer_order.clone();

        with_runtime(|runtime| {
            runtime.turbulence_hue_fusion_enabled = false;
            Ok(())
        })?;
        clear_reports();
        let ordinary_reference =
            crate::render::at_time_gpu_cancelable(&doc, time, &not_cancelled)?.readback_image()?;
        assert!(
            take_terminal_fusion_events().is_empty(),
            "disabled terminal route should not submit terminal work"
        );
        clear_reports();
        let selected_reference = crate::render::at_time_gpu_layer_subset_cancelable(
            &doc,
            &selected,
            time,
            0,
            &not_cancelled,
        )?
        .readback_image()?;
        with_runtime(|runtime| {
            runtime.turbulence_hue_fusion_enabled = true;
            Ok(())
        })?;
        clear_reports();
        let ordinary_actual =
            crate::render::at_time_gpu_cancelable(&doc, time, &not_cancelled)?.readback_image()?;
        let ordinary_events = take_terminal_fusion_events();
        assert_eq!(
            ordinary_events.len(),
            1,
            "only the final eligible middle-layer pair should fuse"
        );
        assert!(
            ordinary_events[0].submitted
                && ordinary_events[0].validation_clean
                && ordinary_events[0].device_healthy
                && ordinary_events[0].canvas_committed
        );
        for (actual, expected) in ordinary_actual
            .pixels
            .iter()
            .zip(&ordinary_reference.pixels)
        {
            for channel in 0..4 {
                assert_eq!(
                    actual[channel].to_bits(),
                    expected[channel].to_bits(),
                    "ordinary composition terminal route changed pixel bits"
                );
            }
        }
        clear_reports();
        let selected_actual = crate::render::at_time_gpu_layer_subset_cancelable(
            &doc,
            &selected,
            time,
            0,
            &not_cancelled,
        )?
        .readback_image()?;
        let preview_events = take_terminal_fusion_events();
        assert_eq!(
            preview_events.len(),
            1,
            "selected preview should route only the eligible pair"
        );
        for (actual, expected) in selected_actual
            .pixels
            .iter()
            .zip(&selected_reference.pixels)
        {
            for channel in 0..4 {
                assert_eq!(
                    actual[channel].to_bits(),
                    expected[channel].to_bits(),
                    "selected preview terminal route changed pixel bits"
                );
            }
        }

        // Roto and particle stages flush an earlier pair to the ordinary resident GPU path.
        for special_kind in ["roto_brush", "particles"] {
            let mut excluded = crate::editor::blank();
            excluded.composition_mut().width = 48;
            excluded.composition_mut().height = 32;
            let layer = &mut excluded.composition_mut().layers[0];
            layer.size = [48.0, 32.0];
            layer.effects = host_recovery_fusion_effects(0.73);
            layer
                .effects
                .push(crate::effects::default_effect(special_kind));
            crate::editor::feature(&mut excluded, "image-effects.v1");
            crate::editor::feature(&mut excluded, "color-effects.v1");
            crate::editor::feature(&mut excluded, "roto-effect.v1");
            crate::editor::feature(&mut excluded, "roto-brush.v1");
            excluded.validate()?;
            with_runtime(|runtime| {
                runtime.turbulence_hue_fusion_enabled = false;
                Ok(())
            })?;
            clear_reports();
            let expected = crate::render::at_time_gpu_cancelable(&excluded, time, &not_cancelled)?
                .readback_image()?;
            assert!(take_terminal_fusion_events().is_empty());
            with_runtime(|runtime| {
                runtime.turbulence_hue_fusion_enabled = true;
                Ok(())
            })?;
            clear_reports();
            let actual = crate::render::at_time_gpu_cancelable(&excluded, time, &not_cancelled)?
                .readback_image()?;
            assert!(
                take_terminal_fusion_events().is_empty(),
                "{special_kind} must exclude the preceding pair from terminal routing"
            );
            assert_eq!(actual.pixels.len(), expected.pixels.len());
            for (actual, expected) in actual.pixels.iter().zip(&expected.pixels) {
                for channel in 0..4 {
                    assert_eq!(
                        actual[channel].to_bits(),
                        expected[channel].to_bits(),
                        "{special_kind} suffix changed nonterminal GPU parity"
                    );
                }
            }
        }

        // A real stored Roto matte after a Q pair is executed on the resident
        // frame route; the pair is flushed before the matte stage.
        struct RotoFixtureDir(std::path::PathBuf);
        impl Drop for RotoFixtureDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let roto_root = std::env::temp_dir().join(format!(
            "afs-terminal-roto-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("test clock after Unix epoch")
                .as_nanos()
        ));
        std::fs::create_dir_all(&roto_root).expect("create stored Roto fixture directory");
        let _roto_cleanup = RotoFixtureDir(roto_root.clone());
        let source_path = roto_root.join("source.png");
        let alpha_path = roto_root.join("alpha.png");
        let segmentation_path = roto_root.join("segmentation.png");
        image::save_buffer(
            &source_path,
            &[220u8, 90, 30, 255].repeat(16),
            4,
            4,
            image::ColorType::Rgba8,
        )
        .expect("write stored Roto source image");
        let alpha: image::ImageBuffer<image::Luma<u16>, Vec<u16>> =
            image::ImageBuffer::from_fn(4, 4, |x, _| {
                image::Luma([[0u16, 16_384, 32_768, 65_535][x as usize]])
            });
        alpha.save(&alpha_path).expect("write stored Roto alpha");
        alpha
            .save(&segmentation_path)
            .expect("write stored Roto segmentation");
        let mut roto_doc = crate::editor::blank();
        roto_doc.composition_mut().width = 4;
        roto_doc.composition_mut().height = 4;
        roto_doc.assets.push(crate::document::ProjectItem {
            path_geometry: None,
            primitive: None,
            id: "terminal-roto-source".into(),
            name: "Terminal Roto source".into(),
            kind: "image".into(),
            size: [4.0, 4.0],
            path: Some(source_path.display().to_string()),
            color_linear: [1.0; 4],
            duration: None,
            shape: None,
        });
        for (id, path) in [
            ("terminal-roto-alpha", &alpha_path),
            ("terminal-roto-segmentation", &segmentation_path),
        ] {
            roto_doc.assets.push(crate::document::ProjectItem {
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
        crate::editor::feature(&mut roto_doc, "project-items.v1");
        crate::editor::feature(&mut roto_doc, "media-sources.v1");
        crate::editor::feature(&mut roto_doc, "image-effects.v1");
        crate::editor::feature(&mut roto_doc, "color-effects.v1");
        crate::editor::feature(&mut roto_doc, "roto-brush.v1");
        crate::editor::feature(&mut roto_doc, "roto-effect.v1");
        let layer_id = roto_doc.composition().layers[0].id.clone();
        {
            let layer = &mut roto_doc.composition_mut().layers[0];
            layer.source = Some("terminal-roto-source".into());
            layer.size = [4.0, 4.0];
            layer.effects = host_recovery_fusion_effects(0.73);
            layer
                .effects
                .push(crate::effects::default_effect("roto_brush"));
        }
        let mut object = crate::roto::new(&roto_doc, &layer_id, 0)?;
        object.enabled = true;
        object.first = 0;
        object.last = 0;
        let roto_time = crate::document::Time::new(0, 1)?;
        let (_, identity) = crate::media::analysis_frame(&roto_doc.assets[0], roto_time)?;
        object.frames.push(crate::roto::Frame {
            frame: 0,
            identity,
            alpha: "terminal-roto-alpha".into(),
            segmentation: "terminal-roto-segmentation".into(),
            alpha_hash: crate::roto::hash(&alpha_path)?,
            segmentation_hash: crate::roto::hash(&segmentation_path)?,
            size: [4, 4],
            revision: object.revision,
            frozen: false,
            absent: false,
        });
        roto_doc.extensions.insert(
            crate::roto::EXT.into(),
            serde_json::to_value([object]).expect("serialize stored Roto object"),
        );
        roto_doc.validate()?;
        clear_reports();
        let roto_frame =
            crate::render::at_time_gpu_cancelable(&roto_doc, roto_time, &not_cancelled)?;
        let roto_pixels = roto_frame.readback_image()?;
        assert!(
            take_terminal_fusion_events().is_empty(),
            "stored Roto matte must execute after ordinary pair dispatch"
        );
        let roto_reports = take_reports();
        assert!(
            roto_reports
                .iter()
                .any(|report| report.effects.len() == 2 && report.effect_passes == 1),
            "the Q turbulence→Hue pair must execute as its resident GPU dispatch before Roto"
        );
        for (x, expected_alpha) in [0.0f32, 16_384.0 / 65_535.0, 32_768.0 / 65_535.0, 1.0]
            .into_iter()
            .enumerate()
        {
            assert!(
                (roto_pixels.pixels[x][3] - expected_alpha).abs() < 0.015,
                "stored Roto matte was not applied at x={x}"
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires native GPU backend; validates the production canvas terminal call"]
    fn native_terminal_pair_blend_matches_separate_q_hue_and_canvas_for_three_modes() {
        let _plugin_registry = enable_fusion_packages_for_test();
        let _restore_fusion = FusionSettingRestore::capture().unwrap();
        clear_reports();
        let not_cancelled = || false;
        for hdr in [false, true] {
            let source_image = host_fusion_test_image(hdr);
            let input = GpuFrame::upload_image(&source_image, 32, hdr).unwrap();
            let input_before = input.readback_image().unwrap().pixels;
            let backdrop = host_fusion_test_image(hdr);
            for amount in [0.0, 0.625, 1.0] {
                // Exercise the canonical Q34 terminal route and Fullwide
                // ordinary-GPU route for each HDR/amount/blend case.
                let effect_cases = [
                    (
                        host_fusion_effects(50_000.0, amount, 8.0, 4.0),
                        "FixedQ30_34",
                        false,
                    ),
                    (host_recovery_fusion_effects(amount), "FixedQ30_34", true),
                    (
                        host_fusion_effects(0.0, amount, 1.0, 2.0),
                        "FixedQ30_34",
                        true,
                    ),
                    (
                        host_fusion_effects(100_000.0, amount, 8.0, 4.0),
                        "Fullwide",
                        false,
                    ),
                ];
                for (effects, expected_precision, expected_zero_alpha) in effect_cases {
                    for mode in ["normal", "multiply", "screen"] {
                        with_runtime(|runtime| {
                            runtime.turbulence_hue_fusion_enabled = false;
                            Ok(())
                        })
                        .unwrap();
                        let (separate, _) =
                            apply_chain_frame(&input, &effects, hdr, 32, &not_cancelled).unwrap();
                        let mut expected =
                            crate::gpu_compositor::GpuCanvas::from_image(&backdrop, 32, hdr)
                                .unwrap();
                        expected
                            .blend_frame(&separate, mode, &not_cancelled)
                            .unwrap();
                        let expected = expected.finish().unwrap().readback_image().unwrap();

                        with_runtime(|runtime| {
                            runtime.turbulence_hue_fusion_enabled = true;
                            Ok(())
                        })
                        .unwrap();
                        if expected_precision == "Fullwide" {
                            let plan = with_runtime(|runtime| {
                                runtime.resolve_effect_chain(
                                    &input,
                                    &effects,
                                    hdr,
                                    32,
                                    &not_cancelled,
                                    false,
                                )
                            })
                            .unwrap();
                            assert!(matches!(
                                plan.prepared[0].route,
                                PreparedRoute::FullwideTurbulence(_)
                            ));
                            assert!(plan.cache_effects().is_none());
                            assert!(plan.physical_fusions.is_empty());
                        }
                        let mut actual =
                            crate::gpu_compositor::GpuCanvas::from_image(&backdrop, 32, hdr)
                                .unwrap();
                        let report = actual
                            .apply_effect_chain(&input, &effects, mode, &not_cancelled)
                            .unwrap();
                        let events = take_terminal_fusion_events();
                        if expected_precision == "Fullwide" {
                            assert!(!report.terminal_blend_submitted);
                            assert!(!report.terminal_blend_validated);
                            assert!(!report.terminal_blend_device_healthy);
                            assert!(!report.terminal_blend_committed);
                            assert_eq!(report.effects.len(), effects.len());
                            assert_eq!(report.effect_passes, 2);
                            assert_eq!(report.precision_passes, 0);
                            assert_eq!(report.readback_bytes, 4);
                            assert_eq!(report.result_copy_bytes, 0);
                            assert!(
                                events.is_empty(),
                                "Fullwide must use ordinary GPU effects plus canvas blend"
                            );
                        } else {
                            assert!(
                                report.terminal_blend_submitted,
                                "mode={mode} HDR={hdr} amount={amount} zero_alpha={expected_zero_alpha}"
                            );
                            assert!(report.terminal_blend_validated);
                            assert!(report.terminal_blend_device_healthy);
                            assert!(report.terminal_blend_committed);
                            assert_eq!(report.result_copy_bytes, 0);
                            assert_eq!(events.len(), 1, "one terminal event per case");
                            let event = &events[0];
                            assert_eq!(event.precision, expected_precision);
                            assert_eq!(event.zero_alpha_variant, expected_zero_alpha);
                            assert!(event.attempted);
                            assert!(
                                event.submitted && event.validation_clean && event.device_healthy
                            );
                            assert!(event.canvas_committed);
                            assert_eq!(event.logical_result_copy_bytes, 0);
                        }
                        let actual = actual.finish().unwrap().readback_image().unwrap();
                        assert_eq!(actual.pixels.len(), expected.pixels.len());
                        for (index, (actual, expected)) in
                            actual.pixels.iter().zip(&expected.pixels).enumerate()
                        {
                            for channel in 0..4 {
                                assert_eq!(
                                    actual[channel].to_bits(),
                                    expected[channel].to_bits(),
                                    "mode={mode} HDR={hdr} amount={amount} pixel={index} channel={channel}"
                                );
                            }
                        }
                        let input_after = input.readback_image().unwrap().pixels;
                        assert_eq!(
                            input_after
                                .iter()
                                .map(|pixel| pixel.map(f32::to_bits))
                                .collect::<Vec<_>>(),
                            input_before
                                .iter()
                                .map(|pixel| pixel.map(f32::to_bits))
                                .collect::<Vec<_>>(),
                            "terminal input texture remains immutable"
                        );
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "requires native GPU backend; validates terminal pair after ordered prefix fusions"]
    fn native_terminal_pair_keeps_prefix_fusions_and_multistage_order() {
        let _plugin_registry = enable_fusion_packages_for_test();
        let _restore_fusion = FusionSettingRestore::capture().unwrap();
        clear_reports();
        let hdr = true;
        let not_cancelled = || false;
        let input = GpuFrame::upload_image(&host_fusion_test_image(hdr), 32, hdr).unwrap();
        let mut effects = host_fusion_effects(50_000.0, 0.0, 5.0, 1.25);
        effects.extend(host_fusion_effects(50_000.0, 0.625, 8.0, 4.0));
        let backdrop = host_fusion_test_image(hdr);

        with_runtime(|runtime| {
            runtime.turbulence_hue_fusion_enabled = false;
            Ok(())
        })
        .unwrap();
        let (separate, separate_report) =
            apply_chain_frame(&input, &effects, hdr, 32, &not_cancelled).unwrap();
        assert_eq!(separate_report.effect_passes, 4);
        let mut expected =
            crate::gpu_compositor::GpuCanvas::from_image(&backdrop, 32, hdr).unwrap();
        expected
            .blend_frame(&separate, "screen", &not_cancelled)
            .unwrap();
        let expected = expected.finish().unwrap().readback_image().unwrap();

        with_runtime(|runtime| {
            runtime.turbulence_hue_fusion_enabled = true;
            Ok(())
        })
        .unwrap();
        let mut actual = crate::gpu_compositor::GpuCanvas::from_image(&backdrop, 32, hdr).unwrap();
        let report = actual
            .apply_effect_chain(&input, &effects, "screen", &not_cancelled)
            .unwrap();
        assert_eq!(
            report.effects,
            effects
                .iter()
                .map(|effect| effect.kind.clone())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            report.effect_passes, 2,
            "one ordinary prefix fusion plus one terminal pair dispatch"
        );
        assert!(
            report.terminal_blend_submitted
                && report.terminal_blend_validated
                && report.terminal_blend_device_healthy
                && report.terminal_blend_committed
        );
        assert_eq!(report.result_copy_bytes, 0);
        let actual = actual.finish().unwrap().readback_image().unwrap();
        for (index, (a, b)) in actual.pixels.iter().zip(&expected.pixels).enumerate() {
            for channel in 0..4 {
                assert_eq!(
                    a[channel].to_bits(),
                    b[channel].to_bits(),
                    "pixel={index} channel={channel}"
                );
            }
        }
    }

    #[test]
    #[ignore = "requires native GPU backend; validates pre-submit terminal cancellation"]
    fn native_terminal_pair_cancellation_before_submit_preserves_canvas_pixels() {
        let _plugin_registry = enable_fusion_packages_for_test();
        clear_reports();
        let hdr = true;
        let backdrop = host_fusion_test_image(hdr);
        let input = GpuFrame::upload_image(&host_fusion_test_image(hdr), 32, hdr).unwrap();
        let effects = host_fusion_effects(50_000.0, 0.625, 8.0, 4.0);
        let mut canvas = crate::gpu_compositor::GpuCanvas::from_image(&backdrop, 32, hdr).unwrap();
        let before = canvas
            .snapshot_for_scene()
            .unwrap()
            .readback_image()
            .unwrap();
        let cancelled = || true;
        assert!(canvas
            .apply_effect_chain(&input, &effects, "normal", &cancelled)
            .is_err());
        let after = canvas.finish().unwrap().readback_image().unwrap();
        for (a, b) in before.pixels.iter().zip(&after.pixels) {
            assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits));
        }
        assert!(take_terminal_fusion_events().is_empty());
    }

    #[test]
    #[ignore = "requires native GPU; validates reduced unbound-stack terminal compositing"]
    fn native_reduced_unbound_stack_fuses_middle_layer_then_blends_wave_suffix() -> crate::Result<()>
    {
        let _registry = enable_fusion_packages_for_test();
        let _restore_fusion = FusionSettingRestore::capture()?;
        let _restore_wave_frame = WaveResultFrameSettingRestore::capture();
        FORCE_WAVE_RESULT_FRAME_FOR_TEST.with(|value| value.set(true));
        let time = crate::document::Time::new(1, 2)?;
        let mut doc = crate::editor::blank();
        crate::precision::set(&mut doc, 32)?;
        {
            let composition = doc.composition_mut();
            composition.width = 48;
            composition.height = 32;
            let base_id = "reduced-stack-base".to_owned();
            let mut bottom = composition.layers[0].clone();
            bottom.id = base_id.clone();
            bottom.name = "Reduced stack base".into();
            bottom.source = None;
            bottom.kind = "solid".into();
            bottom.size = [48.0, 32.0];
            bottom.position = [0.0, 0.0];
            bottom.color_linear = [0.08, 0.16, 0.24, 1.0];
            bottom.tracks.clear();
            bottom.effects.clear();
            bottom.matte = None;

            let mut middle = bottom.clone();
            middle.id = "reduced-stack-terminal-middle".into();
            middle.name = "Reduced stack Turbulence Hue".into();
            middle.color_linear = [0.62, 0.24, 0.12, 0.85];
            middle.effects = host_recovery_fusion_effects(0.73);

            let mut upper = bottom.clone();
            upper.id = "reduced-stack-wave-upper".into();
            upper.name = "Reduced stack ordinary Wave".into();
            upper.color_linear = [0.18, 0.58, 0.34, 0.78];
            let mut wave = crate::effects::default_effect("com.aetherflow.builtin.wave-distort");
            wave.amount = 3.5;
            wave.params.insert("scale".into(), 11.0);
            wave.params.insert("speed".into(), 0.2);
            upper.effects = vec![wave];

            composition.layers = vec![bottom, middle, upper];
            composition.layer_order = vec![
                base_id,
                "reduced-stack-terminal-middle".into(),
                "reduced-stack-wave-upper".into(),
            ];
        }
        crate::editor::feature(&mut doc, "image-effects.v1");
        crate::editor::feature(&mut doc, "color-effects.v1");
        doc.validate()?;
        let before = doc.serialize()?;
        let not_cancelled = || false;

        for divisor in [2, 4] {
            with_runtime(|runtime| {
                runtime.turbulence_hue_fusion_enabled = false;
                Ok(())
            })?;
            clear_reports();
            let ordinary =
                crate::render::at_time_gpu_preview_cancelable(&doc, time, divisor, &not_cancelled)?
                    .readback_image()?;
            assert!(take_terminal_fusion_events().is_empty());

            with_runtime(|runtime| {
                runtime.turbulence_hue_fusion_enabled = true;
                Ok(())
            })?;
            clear_reports();
            let terminal =
                crate::render::at_time_gpu_preview_cancelable(&doc, time, divisor, &not_cancelled)?
                    .readback_image()?;
            let events = take_terminal_fusion_events();
            assert_eq!(
                [terminal.width, terminal.height],
                [48_u32.div_ceil(divisor), 32_u32.div_ceil(divisor)]
            );
            assert_eq!(
                events.len(),
                1,
                "one lower-layer terminal pair per reduced render"
            );
            assert_eq!(events[0].precision, "FixedQ30_34");
            assert!(
                events[0].submitted
                    && events[0].validation_clean
                    && events[0].device_healthy
                    && events[0].canvas_committed
            );
            assert_eq!(events[0].logical_result_copy_bytes, 0);
            assert_eq!(terminal.pixels.len(), ordinary.pixels.len());
            for (index, (actual, expected)) in
                terminal.pixels.iter().zip(&ordinary.pixels).enumerate()
            {
                assert_eq!(
                    actual.map(f32::to_bits),
                    expected.map(f32::to_bits),
                    "divisor={divisor} pixel={index}; later Wave stack contribution changed bits"
                );
            }
            assert_eq!(doc.serialize()?, before);
        }

        // Cancellation before preview dispatch must not create a canvas or a
        // terminal event and must not mutate the source document.
        crate::gpu_compositor::clear_canvas_extent_reports();
        clear_reports();
        let cancelled = || true;
        let cancel_error = crate::render::at_time_gpu_preview_cancelable(&doc, time, 2, &cancelled)
            .err()
            .expect("pre-cancelled reduced preview must fail");
        assert_eq!(cancel_error.code, "RENDER_SUPERSEDED");
        assert!(take_terminal_fusion_events().is_empty());
        assert!(crate::gpu_compositor::take_canvas_extent_reports().is_empty());
        assert_eq!(doc.serialize()?, before);

        // Matte-bearing pair layers and 8/16-bpc canvases remain on the
        // ordinary resident-GPU path, with no terminal commit and exact parity.
        let mut matte_doc = doc.clone();
        matte_doc.composition_mut().layers[1].matte = Some(crate::document::TrackMatte {
            layer: "reduced-stack-base".into(),
            mode: "alpha".into(),
        });
        crate::editor::feature(&mut matte_doc, "blend-mattes.v1");
        matte_doc.validate()?;
        let matte_before = matte_doc.serialize()?;
        with_runtime(|runtime| {
            runtime.turbulence_hue_fusion_enabled = false;
            Ok(())
        })?;
        clear_reports();
        let matte_ordinary =
            crate::render::at_time_gpu_preview_cancelable(&matte_doc, time, 2, &not_cancelled)?
                .readback_image()?;
        assert!(take_terminal_fusion_events().is_empty());
        with_runtime(|runtime| {
            runtime.turbulence_hue_fusion_enabled = true;
            Ok(())
        })?;
        clear_reports();
        let matte_terminal =
            crate::render::at_time_gpu_preview_cancelable(&matte_doc, time, 2, &not_cancelled)?
                .readback_image()?;
        assert!(
            take_terminal_fusion_events().is_empty(),
            "track matte must preserve the ordinary GPU path"
        );
        for (index, (a, b)) in matte_terminal
            .pixels
            .iter()
            .zip(&matte_ordinary.pixels)
            .enumerate()
        {
            assert_eq!(
                a.map(f32::to_bits),
                b.map(f32::to_bits),
                "32-bpc matte fallback pixel={index}"
            );
        }
        assert_eq!(matte_doc.serialize()?, matte_before);
        // Check depth admission independently of the matte exclusion: this
        // clone has no matte and is rendered at both reduced extents.
        let mut depth_doc = doc.clone();
        for depth in [8_u8, 16_u8] {
            crate::precision::set(&mut depth_doc, depth as u32)?;
            let depth_before = depth_doc.serialize()?;
            for divisor in [2, 4] {
                with_runtime(|runtime| {
                    runtime.turbulence_hue_fusion_enabled = false;
                    Ok(())
                })?;
                clear_reports();
                let ordinary = crate::render::at_time_gpu_preview_cancelable(
                    &depth_doc,
                    time,
                    divisor,
                    &not_cancelled,
                )?
                .readback_image()?;
                assert!(take_terminal_fusion_events().is_empty());
                with_runtime(|runtime| {
                    runtime.turbulence_hue_fusion_enabled = true;
                    Ok(())
                })?;
                clear_reports();
                let actual = crate::render::at_time_gpu_preview_cancelable(
                    &depth_doc,
                    time,
                    divisor,
                    &not_cancelled,
                )?
                .readback_image()?;
                assert!(
                    take_terminal_fusion_events().is_empty(),
                    "non-matte depth {depth} entered the 32-bpc terminal route"
                );
                let expected_extent = [48_u32.div_ceil(divisor), 32_u32.div_ceil(divisor)];
                assert_eq!([ordinary.width, ordinary.height], expected_extent);
                assert_eq!([actual.width, actual.height], expected_extent);
                assert_eq!(actual.pixels.len(), ordinary.pixels.len());
                for (index, (a, b)) in actual.pixels.iter().zip(&ordinary.pixels).enumerate() {
                    assert_eq!(
                        a.map(f32::to_bits),
                        b.map(f32::to_bits),
                        "non-matte depth={depth} divisor={divisor} fallback pixel={index}"
                    );
                }
                assert_eq!(depth_doc.serialize()?, depth_before);
            }
        }
        Ok(())
    }

    struct LegacyResultCopyRestore(bool);

    impl LegacyResultCopyRestore {
        fn set(force_copy: bool) -> Self {
            let previous =
                FORCE_LEGACY_RESULT_COPY_FOR_TEST.with(|value| value.replace(force_copy));
            Self(previous)
        }
    }

    impl Drop for LegacyResultCopyRestore {
        fn drop(&mut self) {
            FORCE_LEGACY_RESULT_COPY_FOR_TEST.with(|value| value.set(self.0));
        }
    }

    fn image_bits(image: &Image) -> Vec<[u32; 4]> {
        image
            .pixels
            .iter()
            .map(|pixel| pixel.map(f32::to_bits))
            .collect()
    }

    fn render_with_result_copy_mode(
        input: &GpuFrame,
        effects: &[Effect],
        hdr: bool,
        depth: u32,
        force_copy: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(GpuFrame, GpuEffectReport)> {
        let _route = LegacyResultCopyRestore::set(force_copy);
        with_runtime(|runtime| runtime.process_frame(input, effects, hdr, depth, cancelled))
    }

    #[test]
    #[ignore = "requires native GPU backend; compares direct final writes with the prior copy path"]
    fn native_final_effect_writes_owned_output_without_changing_bits_or_retained_frames() {
        let _plugin_registry = enable_copy_test_packages();
        let _fusion_restore = FusionSettingRestore::capture().unwrap();
        with_runtime(|runtime| {
            runtime.turbulence_hue_fusion_enabled = true;
            Ok(())
        })
        .unwrap();
        let not_cancelled = || false;
        let mut retained = Vec::<(GpuFrame, Vec<[u32; 4]>)>::new();
        let mut retained_inputs = Vec::<(GpuFrame, Vec<[u32; 4]>)>::new();

        for hdr in [false, true] {
            for depth in [8_u32, 16, 32] {
                let input_image = host_fusion_test_image(hdr);
                let input = GpuFrame::upload_image(&input_image, depth as u8, hdr).unwrap();
                let input_bits = image_bits(&input.readback_image().unwrap());
                retained_inputs.push((input.clone(), input_bits.clone()));

                let mut multipass_blur =
                    crate::effects::default_effect("com.aetherflow.builtin.blur");
                multipass_blur.amount = 2.0;
                let mut zero_radius_blur = multipass_blur.clone();
                zero_radius_blur.amount = 0.0;
                let mut one_pass = crate::effects::default_effect(plugin_api::BUILTIN_LEVELS_ID);
                one_pass.amount = 0.625;

                let mut qpair_then_levels = host_recovery_fusion_effects(0.625);
                qpair_then_levels.push(one_pass.clone());
                let mut levels_then_qpair = vec![one_pass.clone()];
                levels_then_qpair.extend(host_recovery_fusion_effects(0.625));
                let effect_cases = vec![
                    ("multipass-blur", vec![multipass_blur.clone()]),
                    ("zero-radius-noop", vec![zero_radius_blur]),
                    ("single-pass-levels", vec![one_pass.clone()]),
                    (
                        "blur-then-levels",
                        vec![multipass_blur.clone(), one_pass.clone()],
                    ),
                    ("levels-then-blur", vec![one_pass.clone(), multipass_blur]),
                    ("qpair-then-levels", qpair_then_levels),
                    ("levels-then-qpair", levels_then_qpair),
                ];
                for (case_name, effects) in effect_cases {
                    let (legacy, legacy_report) = render_with_result_copy_mode(
                        &input,
                        &effects,
                        hdr,
                        depth,
                        true,
                        &not_cancelled,
                    )
                    .unwrap();
                    let (direct, direct_report) = render_with_result_copy_mode(
                        &input,
                        &effects,
                        hdr,
                        depth,
                        false,
                        &not_cancelled,
                    )
                    .unwrap();
                    assert_eq!(
                        legacy_report.effects, direct_report.effects,
                        "{case_name} hdr={hdr} depth={depth}"
                    );
                    assert_eq!(legacy_report.effect_passes, direct_report.effect_passes);
                    assert_eq!(
                        legacy_report.precision_passes,
                        direct_report.precision_passes
                    );
                    if case_name == "qpair-then-levels" || case_name == "levels-then-qpair" {
                        let expected_effect_passes = if depth == 32 { 2 } else { 3 };
                        assert_eq!(
                            legacy_report.effect_passes, expected_effect_passes,
                            "{case_name} should fuse only the adjacent Q pair when admitted"
                        );
                    }
                    assert_eq!(
                        legacy_report.result_copy_bytes,
                        u64::from(input.width()) * u64::from(input.height()) * 16,
                        "legacy path should retain one owned-result copy"
                    );
                    assert_eq!(
                        direct_report.result_copy_bytes, 0,
                        "direct final write should remove only the owned-result copy"
                    );
                    let legacy_bits = image_bits(&legacy.readback_image().unwrap());
                    let direct_bits = image_bits(&direct.readback_image().unwrap());
                    assert_eq!(
                        legacy_bits, direct_bits,
                        "{case_name} hdr={hdr} depth={depth}"
                    );
                    if case_name == "zero-radius-noop" && depth == 32 {
                        assert_eq!(
                            legacy_bits, input_bits,
                            "32-bpc zero-radius blur must be identity"
                        );
                    }
                    retained.push((legacy, legacy_bits));
                    retained.push((direct, direct_bits));
                }

                if depth == 32 {
                    let effects = host_recovery_fusion_effects(0.625);
                    let (legacy, legacy_report) = render_with_result_copy_mode(
                        &input,
                        &effects,
                        hdr,
                        depth,
                        true,
                        &not_cancelled,
                    )
                    .unwrap();
                    let (direct, direct_report) = render_with_result_copy_mode(
                        &input,
                        &effects,
                        hdr,
                        depth,
                        false,
                        &not_cancelled,
                    )
                    .unwrap();
                    assert_eq!(
                        legacy_report.effect_passes, 1,
                        "expected one fused turbulence/Hue dispatch"
                    );
                    assert_eq!(legacy_report.effect_passes, direct_report.effect_passes);
                    assert_eq!(
                        legacy_report.precision_passes,
                        direct_report.precision_passes
                    );
                    assert_eq!(legacy_report.result_copy_bytes, 23 * 15 * 16);
                    assert_eq!(direct_report.result_copy_bytes, 0);
                    let legacy_bits = image_bits(&legacy.readback_image().unwrap());
                    let direct_bits = image_bits(&direct.readback_image().unwrap());
                    assert_eq!(legacy_bits, direct_bits, "fused pair hdr={hdr}");
                    retained.push((legacy, legacy_bits));
                    retained.push((direct, direct_bits));
                }
            }
        }

        // More calls have reused Runtime.frame since these were produced.
        // Every returned frame must still own stable pixels independent of
        // ping-pong scratch and of its sibling result texture.
        for (frame, expected) in &retained {
            assert_eq!(image_bits(&frame.readback_image().unwrap()), *expected);
        }
        for (frame, expected) in &retained_inputs {
            assert_eq!(image_bits(&frame.readback_image().unwrap()), *expected);
        }
        let input = &retained_inputs[0].0;
        let effects = vec![crate::effects::default_effect(
            plugin_api::BUILTIN_LEVELS_ID,
        )];
        let cancelled = || true;
        let cancel_error = match render_with_result_copy_mode(
            input,
            &effects,
            input.hdr(),
            u32::from(input.depth()),
            false,
            &cancelled,
        ) {
            Ok(_) => panic!("cancelled effect chain must not expose an output frame"),
            Err(error) => error,
        };
        assert_eq!(cancel_error.code, "RENDER_SUPERSEDED");
        let invalid_depth_error = match render_with_result_copy_mode(
            input,
            &effects,
            input.hdr(),
            24,
            false,
            &not_cancelled,
        ) {
            Ok(_) => panic!("invalid precision must not expose an output frame"),
            Err(error) => error,
        };
        assert_eq!(invalid_depth_error.code, "INVALID_VALUE");
        let mismatched_source_error = match render_with_result_copy_mode(
            input,
            &effects,
            input.hdr(),
            16,
            false,
            &not_cancelled,
        ) {
            Ok(_) => panic!("source/precision mismatch must not expose an output frame"),
            Err(error) => error,
        };
        assert_eq!(mismatched_source_error.code, "GPU_CONTEXT_MISMATCH");
        let mismatched_hdr_error = match render_with_result_copy_mode(
            input,
            &effects,
            !input.hdr(),
            u32::from(input.depth()),
            false,
            &not_cancelled,
        ) {
            Ok(_) => panic!("source/HDR mismatch must not expose an output frame"),
            Err(error) => error,
        };
        assert_eq!(mismatched_hdr_error.code, "GPU_CONTEXT_MISMATCH");

        // A genuinely foreign native context is rejected before any shared
        // runtime dispatch. The frame is only a metadata/ownership probe; its
        // texture contents are never read by the rejected call.
        let foreign_context = crate::gpu_context::GpuContext::standalone()
            .expect("create independent native GPU context");
        let foreign_texture = crate::gpu_frame::create_frame_texture(
            &foreign_context,
            input.width(),
            input.height(),
            "foreign-context refusal test",
        );
        let foreign_input = GpuFrame::from_texture(
            foreign_context.clone(),
            std::sync::Arc::new(foreign_texture),
            input.width(),
            input.height(),
            input.time(),
            input.role(),
            input.depth(),
            input.hdr(),
        )
        .unwrap();
        let foreign_context_error = match render_with_result_copy_mode(
            &foreign_input,
            &effects,
            foreign_input.hdr(),
            u32::from(foreign_input.depth()),
            false,
            &not_cancelled,
        ) {
            Ok(_) => panic!("foreign GPU context must not expose an output frame"),
            Err(error) => error,
        };
        assert_eq!(foreign_context_error.code, "GPU_CONTEXT_MISMATCH");
        drop(foreign_input);
        drop(foreign_context);

        // The same post-submit cancellation hook used by the terminal native
        // regression is checked on ordinary direct-output dispatch too.
        // GPU work is submitted; publication is refused after validation.
        struct LateCancelRestore(bool);
        impl LateCancelRestore {
            fn set() -> Self {
                Self(CANCEL_TERMINAL_AFTER_SUBMIT_FOR_TEST.with(|flag| flag.replace(true)))
            }
        }
        impl Drop for LateCancelRestore {
            fn drop(&mut self) {
                CANCEL_TERMINAL_AFTER_SUBMIT_FOR_TEST.with(|flag| flag.set(self.0));
            }
        }
        for depth in [8_u32, 32] {
            let (late_cancel_input, expected_input_bits) = retained_inputs
                .iter()
                .find(|(frame, _)| u32::from(frame.depth()) == depth)
                .expect("matrix retained an input for each precision under test");
            let mut levels = crate::effects::default_effect(plugin_api::BUILTIN_LEVELS_ID);
            levels.amount = 0.625;
            let _late_cancel = LateCancelRestore::set();
            let late_cancel_error = match render_with_result_copy_mode(
                late_cancel_input,
                &[levels],
                late_cancel_input.hdr(),
                depth,
                false,
                &not_cancelled,
            ) {
                Ok(_) => panic!("late-cancelled direct dispatch must not publish its output"),
                Err(error) => error,
            };
            assert_eq!(late_cancel_error.code, "RENDER_SUPERSEDED");
            assert!(!CANCEL_TERMINAL_AFTER_SUBMIT_FOR_TEST.with(std::cell::Cell::get));
            assert_eq!(
                image_bits(&late_cancel_input.readback_image().unwrap()),
                *expected_input_bits,
                "late cancellation must leave the source frame unchanged at {depth} bpc"
            );
        }
        for (frame, expected) in &retained {
            assert_eq!(
                image_bits(&frame.readback_image().unwrap()),
                *expected,
                "late cancellation must not alter a previously published result"
            );
        }

        assert_eq!(
            image_bits(&input.readback_image().unwrap()),
            retained_inputs[0].1
        );
        let (after_refusals, after_refusals_report) = render_with_result_copy_mode(
            input,
            &effects,
            input.hdr(),
            u32::from(input.depth()),
            false,
            &not_cancelled,
        )
        .unwrap();
        assert_eq!(after_refusals_report.result_copy_bytes, 0);
        let _ = after_refusals.readback_image().unwrap();
        let empty_error = match render_with_result_copy_mode(
            input,
            &[],
            input.hdr(),
            u32::from(input.depth()),
            false,
            &not_cancelled,
        ) {
            Ok(_) => panic!("empty effect chains must be rejected before dispatch"),
            Err(error) => error,
        };
        assert_eq!(empty_error.code, "INVALID_VALUE");
    }
}
