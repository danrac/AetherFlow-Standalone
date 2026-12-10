//! Pinned OpenMVG/VLFeat orientation and RootSIFT descriptor GPU stage.
//!
//! This module is intentionally not exported yet. Its implementation must be
//! checked against OpenMVG 2.1 `ComputeFeatures -m SIFT` before Camera can use
//! it. It consumes the VLFeat scale-space and localizer only; Anatomy helpers
//! are not accepted here.

use crate::{
    error,
    gpu_context::{self, GpuContext},
    gpu_sift::GpuSiftScaleSpace,
    gpu_vl_sift::{GpuVlFeatKeypoints, VlFeatKeypoint},
    Result,
};
use std::sync::{Arc, Mutex, OnceLock};
use wgpu::util::DeviceExt;

const KEYPOINT_CAP: usize = 262_144;
const ORIENTATION_WORKGROUP_STORAGE_BYTES: u32 = 8 * 1024;
const KEYPOINT_WORDS: usize = 8;
const RECORD_WORDS: usize = 34; // orientation, validity, 128 descriptor bytes
const DEBUG_STAGE_WORDS: usize = 769; // 6 x 128 f32 stages + sum
const DEBUG_SAMPLE_HEADER_WORDS: usize = 2; // contribution count + overflow flag
const DEBUG_SAMPLE_CAP: usize = 8192;
const DEBUG_SAMPLE_WORDS: usize = 23;
const DEBUG_WORDS_PER_ORIENTATION: usize =
    DEBUG_STAGE_WORDS + DEBUG_SAMPLE_HEADER_WORDS + DEBUG_SAMPLE_CAP * DEBUG_SAMPLE_WORDS;

fn words_as_le_bytes(words: &[u32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(words.len() * 4);
    for word in words {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes
}

const FEATURES_WGSL: &str = r#"
struct Params {
    image: vec4<u32>, // width, height, keypoint count, octave
    selection: vec4<u32>, // scale, output capacity, grid width, reserved
    debug_targets: vec4<u32>, // selected keypoint indices, reserved
}
struct Keypoint {
    x: f32, y: f32, sigma: f32, response: f32,
    octave: u32, scale: u32, column: u32, row: u32,
}
struct FeatureRecord {
    angle: f32,
    valid: u32,
    descriptor: array<u32, 32>,
}

@group(0) @binding(0) var gaussian: texture_2d<f32>;
@group(0) @binding(1) var<uniform> params: Params;
@group(0) @binding(2) var<storage, read> keypoints: array<Keypoint>;
@group(0) @binding(3) var<storage, read> exp_table: array<vec2<u32>>;
@group(0) @binding(4) var<storage, read_write> features: array<FeatureRecord>;
// DEBUG_ONLY_BEGIN
@group(0) @binding(5) var<storage, read_write> debug_data: array<u32>;
// DEBUG_ONLY_END

const PI: f32 = 3.14159265358979323846;
const TWO_PI: f32 = 6.28318530717958647692;
const EPSILON_F: f32 = 1.19209290e-7;
// DEBUG_ONLY_BEGIN
const DEBUG_CAPTURE: bool = false;
const DEBUG_STAGE_WORDS: u32 = 769u;
const DEBUG_SAMPLE_HEADER_WORDS: u32 = 2u;
const DEBUG_SAMPLE_CAP: u32 = 8192u;
const DEBUG_SAMPLE_WORDS: u32 = 23u;
const DEBUG_WORDS_PER_ORIENTATION: u32 =
    DEBUG_STAGE_WORDS + DEBUG_SAMPLE_HEADER_WORDS + DEBUG_SAMPLE_CAP * DEBUG_SAMPLE_WORDS;
// DEBUG_ONLY_END

// One workgroup cooperatively evaluates a keypoint's descriptor samples.
// Sample lanes compute gradients/weights in parallel; lane zero folds the
// 64-sample tile in canonical dy-major, dx-minor order so each histogram bin
// retains VLFeat's serial floating-point accumulation order.
var<workgroup> cooperative_histogram: array<f32, 128>;
var<workgroup> cooperative_bins: array<u32, 512>;
var<workgroup> cooperative_weights: array<f32, 512>;
var<workgroup> cooperative_angles: array<f32, 4>;
var<workgroup> cooperative_angle_count: u32;

fn sift_fast_resqrt(value: f32) -> f32 {
    var estimate = bitcast<f32>(0x5f3759dfu - (bitcast<u32>(value) >> 1u));
    let half = 0.5 * value;
    estimate = estimate * (1.5 - half * estimate * estimate);
    estimate = estimate * (1.5 - half * estimate * estimate);
    return estimate;
}

fn sift_fast_sqrt(value: f32) -> f32 {
    if value < 1e-8 { return 0.0; }
    return value * sift_fast_resqrt(value);
}

// Binary64 emulation uses integer words because Metal's WGSL fast-math mode
// reassociates error-free floating-point transforms. Values in this kernel's
// exp-table path are nonnegative, finite, and normal.
struct U64Pair { lo: u32, hi: u32 }
struct U128Words { words: array<u32, 8> }
struct SignedPair { magnitude: U64Pair, negative: u32 }

// Orientation pixels are prepared by all workgroup lanes; lane zero folds
// the exact binary64 contributions in canonical dy-major/dx-minor order.
var<workgroup> cooperative_orientation_histogram: array<U64Pair, 36>;
var<workgroup> cooperative_orientation_lower_bins: array<u32, 64>;
var<workgroup> cooperative_orientation_upper_bins: array<u32, 64>;
var<workgroup> cooperative_orientation_lower_values: array<U64Pair, 64>;
var<workgroup> cooperative_orientation_upper_values: array<U64Pair, 64>;
var<workgroup> cooperative_orientation_x: U64Pair;
var<workgroup> cooperative_orientation_y: U64Pair;
var<workgroup> cooperative_orientation_sigma_window: U64Pair;
var<workgroup> cooperative_orientation_radial_reciprocal: U64Pair;
var<workgroup> cooperative_orientation_bin_reciprocal: U64Pair;
var<workgroup> cooperative_orientation_circular_limit: U64Pair;
var<workgroup> cooperative_orientation_window_radius: i32;

fn pair_exponent(value: U64Pair) -> u32 { return (value.hi >> 20u) & 2047u; }
fn pair_significand(value: U64Pair) -> U64Pair {
    return U64Pair(value.lo, (value.hi & 1048575u) | 1048576u);
}
fn pair_zero() -> U64Pair { return U64Pair(0u, 0u); }
fn pair_is_zero(value: U64Pair) -> bool { return (value.lo | value.hi) == 0u; }

fn pair_shift_jam(value: U64Pair, shift: u32) -> U64Pair {
    if shift == 0u { return value; }
    var result = pair_zero();
    var lost = false;
    if shift < 32u {
        lost = (value.lo & ((1u << shift) - 1u)) != 0u;
        result.lo = (value.lo >> shift) | (value.hi << (32u - shift));
        result.hi = value.hi >> shift;
    } else if shift == 32u {
        lost = value.lo != 0u;
        result.lo = value.hi;
    } else if shift < 64u {
        let high_shift = shift - 32u;
        lost = value.lo != 0u || (value.hi & ((1u << high_shift) - 1u)) != 0u;
        result.lo = value.hi >> high_shift;
    } else {
        lost = !pair_is_zero(value);
    }
    if lost { result.lo |= 1u; }
    return result;
}

fn pair_add_positive(left: U64Pair, right: U64Pair) -> U64Pair {
    if pair_is_zero(left) { return right; }
    if pair_is_zero(right) { return left; }
    var a = left;
    var b = right;
    var exp_a = pair_exponent(a);
    var exp_b = pair_exponent(b);
    if exp_a < exp_b || (exp_a == exp_b && (a.hi < b.hi || (a.hi == b.hi && a.lo < b.lo))) {
        let swap = a; a = b; b = swap;
        exp_a = pair_exponent(a); exp_b = pair_exponent(b);
    }
    let sig_a = pair_significand(a);
    let sig_b = pair_significand(b);
    let ext_a = U64Pair(sig_a.lo << 3u, (sig_a.hi << 3u) | (sig_a.lo >> 29u));
    let ext_b = pair_shift_jam(U64Pair(sig_b.lo << 3u, (sig_b.hi << 3u) | (sig_b.lo >> 29u)), exp_a - exp_b);
    let low_sum = ext_a.lo + ext_b.lo;
    var sum = U64Pair(low_sum, ext_a.hi + ext_b.hi + select(0u, 1u, low_sum < ext_a.lo));
    var result_exp = exp_a;
    if (sum.hi & 16777216u) != 0u {
        sum = pair_shift_jam(sum, 1u);
        result_exp += 1u;
    }
    var significand = U64Pair((sum.lo >> 3u) | (sum.hi << 29u), sum.hi >> 3u);
    let round_bits = sum.lo & 7u;
    if round_bits > 4u || (round_bits == 4u && (significand.lo & 1u) != 0u) {
        let rounded_low = significand.lo + 1u;
        significand.lo = rounded_low;
        significand.hi += select(0u, 1u, rounded_low == 0u);
    }
    if significand.hi >= 2097152u {
        significand = pair_shift_jam(significand, 1u);
        result_exp += 1u;
    }
    return U64Pair(significand.lo, (result_exp << 20u) | (significand.hi & 1048575u));
}

fn pair_subtract_positive(left: U64Pair, right: U64Pair) -> U64Pair {
    if pair_is_zero(right) { return left; }
    if left.lo == right.lo && left.hi == right.hi { return pair_zero(); }
    var a = left;
    var b = right;
    let exp_a = pair_exponent(a);
    let exp_b = pair_exponent(b);
    let sig_a = pair_significand(a);
    let sig_b = pair_significand(b);
    let ext_a = U64Pair(sig_a.lo << 3u, (sig_a.hi << 3u) | (sig_a.lo >> 29u));
    let ext_b = pair_shift_jam(U64Pair(sig_b.lo << 3u, (sig_b.hi << 3u) | (sig_b.lo >> 29u)), exp_a - exp_b);
    let borrow = select(0u, 1u, ext_a.lo < ext_b.lo);
    var difference = U64Pair(ext_a.lo - ext_b.lo, ext_a.hi - ext_b.hi - borrow);
    var result_exp = exp_a;
    loop {
        if (difference.hi & 8388608u) != 0u || result_exp == 0u { break; }
        difference = U64Pair((difference.lo << 1u), (difference.hi << 1u) | (difference.lo >> 31u));
        result_exp -= 1u;
    }
    let round_bits = difference.lo & 7u;
    var significand = U64Pair((difference.lo >> 3u) | (difference.hi << 29u), difference.hi >> 3u);
    if round_bits > 4u || (round_bits == 4u && (significand.lo & 1u) != 0u) {
        let rounded_low = significand.lo + 1u;
        significand.lo = rounded_low;
        significand.hi += select(0u, 1u, rounded_low == 0u);
    }
    if significand.hi >= 2097152u {
        significand = pair_shift_jam(significand, 1u);
        result_exp += 1u;
    }
    return U64Pair(significand.lo, (result_exp << 20u) | (significand.hi & 1048575u));
}

fn product_word(product: U128Words, index: u32) -> u32 { return product.words[index]; }
fn product_bit(product: U128Words, bit: u32) -> u32 {
    return (product_word(product, bit / 16u) >> (bit & 15u)) & 1u;
}
fn pair_multiply_positive(left: U64Pair, right: U64Pair) -> U64Pair {
    if pair_is_zero(left) || pair_is_zero(right) { return pair_zero(); }
    let a = pair_significand(left);
    let b = pair_significand(right);
    var a16: array<u32, 4>;
    var b16: array<u32, 4>;
    a16[0] = a.lo & 65535u; a16[1] = a.lo >> 16u; a16[2] = a.hi & 65535u; a16[3] = a.hi >> 16u;
    b16[0] = b.lo & 65535u; b16[1] = b.lo >> 16u; b16[2] = b.hi & 65535u; b16[3] = b.hi >> 16u;
    var words: array<u32, 8>;
    for (var i = 0u; i < 4u; i += 1u) {
        var carry = 0u;
        for (var j = 0u; j < 4u; j += 1u) {
            let slot = i + j;
            let current = words[slot] + a16[i] * b16[j] + carry;
            words[slot] = current & 65535u;
            carry = current >> 16u;
        }
        var slot = i + 4u;
        loop {
            if carry == 0u || slot >= 8u { break; }
            let current = words[slot] + carry;
            words[slot] = current & 65535u;
            carry = current >> 16u;
            slot += 1u;
        }
    }
    let product = U128Words(words);
    var highest = 105u;
    if product_bit(product, 105u) == 0u { highest = 104u; }
    let shift = highest - 52u;
    // The normalized 53-bit product begins at bit 52 or 53. Pack its
    // 16-bit limbs into four 32-bit words and extract the retained bits,
    // guard, and sticky bits with constant shifts. The former per-bit loops
    // were on the hot descriptor path and compiled into thousands of
    // dependent integer operations for each Gaussian sample.
    let word0 = product.words[0] | (product.words[1] << 16u);
    let word1 = product.words[2] | (product.words[3] << 16u);
    let word2 = product.words[4] | (product.words[5] << 16u);
    let word3 = product.words[6] | (product.words[7] << 16u);
    let low_shift = shift - 32u; // 20 or 21 for the normalized product.
    let high_shift = 32u - low_shift;
    var significand = U64Pair(
        (word1 >> low_shift) | (word2 << high_shift),
        ((word2 >> low_shift) | (word3 << high_shift)) & 2097151u,
    );
    let guard_shift = low_shift - 1u;
    let guard = (word1 >> guard_shift) & 1u;
    let sticky_mask = (1u << guard_shift) - 1u;
    let sticky = word0 != 0u || (word1 & sticky_mask) != 0u;
    if guard != 0u && (sticky || (significand.lo & 1u) != 0u) {
        let next = significand.lo + 1u;
        significand.lo = next;
        significand.hi += select(0u, 1u, next == 0u);
    }
    var exponent = pair_exponent(left) + pair_exponent(right) - 1023u;
    if highest == 105u { exponent += 1u; }
    if significand.hi >= 2097152u {
        significand = pair_shift_jam(significand, 1u);
        exponent += 1u;
    }
    return U64Pair(significand.lo, (exponent << 20u) | (significand.hi & 1048575u));
}

fn pair_from_f32(value: f32) -> U64Pair {
    let bits = bitcast<u32>(value);
    let exponent = (bits >> 23u) & 255u;
    let fraction = bits & 8388607u;
    if exponent == 0u && fraction == 0u { return pair_zero(); }
    var normalized = fraction;
    var double_exponent = 0u;
    if exponent != 0u {
        double_exponent = exponent + 896u;
    } else {
        var highest = 0u;
        for (var bit = 0u; bit < 23u; bit += 1u) { if fraction >= (1u << bit) { highest = bit; } }
        normalized = fraction << (23u - highest);
        double_exponent = highest + 874u;
    }
    normalized &= 8388607u;
    return U64Pair(normalized << 29u, (double_exponent << 20u) | (normalized >> 3u));
}

fn pair_floor_u32(value: U64Pair) -> u32 {
    let exponent = pair_exponent(value);
    if exponent < 1023u { return 0u; }
    let shift = exponent - 1023u;
    let significand = pair_significand(value);
    if shift >= 32u { return 0xffffffffu; }
    if shift >= 20u { return (significand.hi << (shift - 20u)) | (significand.lo >> (52u - shift)); }
    return significand.hi >> (20u - shift);
}

fn pair_from_u32(value: u32) -> U64Pair {
    if value == 0u { return pair_zero(); }
    var highest = 0u;
    for (var bit = 0u; bit < 32u; bit += 1u) { if value >= (1u << bit) { highest = bit; } }
    let normalized = value << (20u - highest);
    return U64Pair(0u, ((1023u + highest) << 20u) | (normalized & 1048575u));
}

fn pair_to_f32(value: U64Pair) -> f32 {
    let exponent = pair_exponent(value);
    if pair_is_zero(value) { return 0.0; }
    let significand = pair_significand(value);
    let f32_exp = exponent - 896u;
    var mantissa = (significand.hi << 3u) | (significand.lo >> 29u);
    let discarded = significand.lo & 0x1fffffffu;
    let halfway = 0x10000000u;
    if discarded > halfway || (discarded == halfway && (mantissa & 1u) != 0u) { mantissa += 1u; }
    var out_exp = f32_exp;
    if mantissa >= 16777216u { mantissa >>= 1u; out_exp += 1u; }
    return bitcast<f32>((out_exp << 23u) | (mantissa & 8388607u));
}

fn pair_less_positive(left: U64Pair, right: U64Pair) -> bool {
    let left_exp = pair_exponent(left);
    let right_exp = pair_exponent(right);
    return left_exp < right_exp
        || (left_exp == right_exp && (left.hi < right.hi || (left.hi == right.hi && left.lo < right.lo)));
}

fn pair_scale_pow2(value: U64Pair, exponent: u32) -> U64Pair {
    if pair_is_zero(value) { return value; }
    return U64Pair(value.lo, value.hi + (exponent << 20u));
}

fn pair_unscale_pow2(value: U64Pair, exponent: u32) -> U64Pair {
    if pair_is_zero(value) { return value; }
    return U64Pair(value.lo, value.hi - (exponent << 20u));
}

fn pair_divide_positive(numerator: U64Pair, denominator: U64Pair) -> U64Pair {
    if pair_is_zero(numerator) { return pair_zero(); }
    if pair_is_zero(denominator) { return pair_zero(); }
    let numerator_significand = pair_significand(numerator);
    let denominator_significand = pair_significand(denominator);
    let numerator_is_smaller = pair_words_less(numerator_significand, denominator_significand);
    var remainder: U64Pair;
    var exponent = i32(pair_exponent(numerator)) - i32(pair_exponent(denominator)) + 1023;
    if numerator_is_smaller {
        remainder = pair_words_subtract(pair_words_shift_left_one(numerator_significand), denominator_significand);
        exponent -= 1;
    } else {
        remainder = pair_words_subtract(numerator_significand, denominator_significand);
    }

    // The normalized quotient starts with its implicit leading one. Generate
    // the remaining 52 significand bits by exact binary long division.
    var quotient = U64Pair(1u, 0u);
    for (var bit = 0u; bit < 52u; bit += 1u) {
        remainder = pair_words_shift_left_one(remainder);
        let quotient_bit = !pair_words_less(remainder, denominator_significand);
        if quotient_bit {
            remainder = pair_words_subtract(remainder, denominator_significand);
        }
        quotient = pair_words_shift_left_one(quotient);
        if quotient_bit { quotient.lo |= 1u; }
    }

    // Round the exact quotient to nearest-even using its integer remainder.
    let twice_remainder = pair_words_shift_left_one(remainder);
    let round_up = pair_words_less(denominator_significand, twice_remainder)
        || (twice_remainder.lo == denominator_significand.lo
            && twice_remainder.hi == denominator_significand.hi
            && (quotient.lo & 1u) != 0u);
    if round_up {
        quotient.lo += 1u;
        if quotient.lo == 0u { quotient.hi += 1u; }
    }
    if quotient.hi >= 2097152u {
        quotient = U64Pair((quotient.lo >> 1u) | (quotient.hi << 31u), quotient.hi >> 1u);
        exponent += 1;
    }
    return U64Pair(quotient.lo, (u32(exponent) << 20u) | (quotient.hi & 1048575u));
}

fn pair_words_less(left: U64Pair, right: U64Pair) -> bool {
    return left.hi < right.hi || (left.hi == right.hi && left.lo < right.lo);
}

fn pair_words_shift_left_one(value: U64Pair) -> U64Pair {
    return U64Pair(value.lo << 1u, (value.hi << 1u) | (value.lo >> 31u));
}

fn pair_words_subtract(left: U64Pair, right: U64Pair) -> U64Pair {
    let borrow = select(0u, 1u, left.lo < right.lo);
    return U64Pair(left.lo - right.lo, left.hi - right.hi - borrow);
}

fn pair_divmod_small_by_three(value: u32) -> vec2<u32> {
    // Callers pass one base-2^16 long-division partial: at most
    // 3 * 65536 - 1 because the prior remainder is in 0..=2. This
    // reciprocal-free correction is exact for that range.
    var quotient = (value >> 2u) + (value >> 4u);
    quotient += quotient >> 4u;
    quotient += quotient >> 8u;
    quotient += quotient >> 16u;
    let residual = value - 3u * quotient;
    quotient += (11u * residual) >> 5u;
    return vec2<u32>(quotient, value - 3u * quotient);
}

fn pair_divide_by_three(value: U64Pair) -> U64Pair {
    if pair_is_zero(value) { return pair_zero(); }
    let significand = pair_significand(value);
    let numerator_lo = significand.lo << 2u;
    let numerator_hi = (significand.hi << 2u) | (significand.lo >> 30u);
    let chunk3 = numerator_hi >> 16u;
    let chunk2 = numerator_hi & 65535u;
    let chunk1 = numerator_lo >> 16u;
    let chunk0 = numerator_lo & 65535u;

    let partial3 = chunk3;
    let quotient_remainder3 = pair_divmod_small_by_three(partial3);
    let quotient3 = quotient_remainder3.x;
    let remainder3 = quotient_remainder3.y;
    let partial2 = remainder3 * 65536u + chunk2;
    let quotient_remainder2 = pair_divmod_small_by_three(partial2);
    let quotient2 = quotient_remainder2.x;
    let remainder2 = quotient_remainder2.y;
    let partial1 = remainder2 * 65536u + chunk1;
    let quotient_remainder1 = pair_divmod_small_by_three(partial1);
    let quotient1 = quotient_remainder1.x;
    let remainder1 = quotient_remainder1.y;
    let partial0 = remainder1 * 65536u + chunk0;
    let quotient_remainder0 = pair_divmod_small_by_three(partial0);
    let quotient0 = quotient_remainder0.x;
    let remainder0 = quotient_remainder0.y;

    var quotient = U64Pair((quotient1 << 16u) | quotient0, (quotient3 << 16u) | quotient2);
    var exponent = pair_exponent(value) - 2u;
    if quotient.hi >= 2097152u {
        let retained_low = (quotient.lo >> 1u) | (quotient.hi << 31u);
        let retained_high = quotient.hi >> 1u;
        let guard = quotient.lo & 1u;
        if guard != 0u && (remainder0 != 0u || (retained_low & 1u) != 0u) {
            let rounded_low = retained_low + 1u;
            quotient = U64Pair(rounded_low, retained_high + select(0u, 1u, rounded_low == 0u));
        } else {
            quotient = U64Pair(retained_low, retained_high);
        }
        exponent += 1u;
    } else if remainder0 == 2u {
        let rounded_low = quotient.lo + 1u;
        quotient = U64Pair(rounded_low, quotient.hi + select(0u, 1u, rounded_low == 0u));
    }

    if quotient.hi >= 2097152u {
        quotient = U64Pair((quotient.lo >> 1u) | (quotient.hi << 31u), quotient.hi >> 1u);
        exponent += 1u;
    }
    return U64Pair(quotient.lo, (exponent << 20u) | (quotient.hi & 1048575u));
}

fn signed_subtract_positive(left: U64Pair, right: U64Pair) -> SignedPair {
    if pair_less_positive(left, right) {
        return SignedPair(pair_subtract_positive(right, left), 1u);
    }
    return SignedPair(pair_subtract_positive(left, right), 0u);
}

fn signed_add_positive(value: SignedPair, addend: U64Pair) -> SignedPair {
    if value.negative == 0u {
        return SignedPair(pair_add_positive(value.magnitude, addend), 0u);
    }
    if pair_less_positive(value.magnitude, addend) {
        return SignedPair(pair_subtract_positive(addend, value.magnitude), 0u);
    }
    return SignedPair(pair_subtract_positive(value.magnitude, addend), 1u);
}

fn signed_add(left: SignedPair, right: SignedPair) -> SignedPair {
    if left.negative == right.negative {
        return SignedPair(pair_add_positive(left.magnitude, right.magnitude), left.negative);
    }
    if pair_less_positive(left.magnitude, right.magnitude) {
        return SignedPair(pair_subtract_positive(right.magnitude, left.magnitude), right.negative);
    }
    return SignedPair(pair_subtract_positive(left.magnitude, right.magnitude), left.negative);
}

fn signed_subtract(left: SignedPair, right: SignedPair) -> SignedPair {
    var negated = right;
    if !pair_is_zero(negated.magnitude) { negated.negative = 1u - negated.negative; }
    return signed_add(left, negated);
}

fn signed_from_positive(value: U64Pair) -> SignedPair {
    return SignedPair(value, 0u);
}

fn signed_multiply(left: SignedPair, right: SignedPair) -> SignedPair {
    return SignedPair(pair_multiply_positive(left.magnitude, right.magnitude), left.negative ^ right.negative);
}

fn signed_multiply_positive(value: SignedPair, factor: U64Pair) -> SignedPair {
    return SignedPair(pair_multiply_positive(value.magnitude, factor), value.negative);
}

fn signed_divide(value: SignedPair, denominator: SignedPair) -> SignedPair {
    return SignedPair(
        pair_divide_positive(value.magnitude, denominator.magnitude),
        value.negative ^ denominator.negative,
    );
}

fn signed_to_f32(value: SignedPair) -> f32 {
    let bits = bitcast<u32>(pair_to_f32(value.magnitude));
    return bitcast<f32>((bits & 0x7fffffffu) | (value.negative << 31u));
}

fn fast_expn_binary64(value: U64Pair) -> U64Pair {
    let max_value = U64Pair(0u, 0x40390000u); // exact binary64 25.0
    if pair_less_positive(max_value, value) { return pair_zero(); }
    let scale = U64Pair(0x47ae147bu, 0x40247ae1u); // exact binary64 256/25
    let coordinate = pair_multiply_positive(value, scale);
    let index = min(pair_floor_u32(coordinate), 255u);
    let fraction = pair_subtract_positive(coordinate, pair_from_u32(index));
    let a = U64Pair(exp_table[index].x, exp_table[index].y);
    let b = U64Pair(exp_table[index + 1u].x, exp_table[index + 1u].y);
    let difference = signed_subtract(signed_from_positive(b), signed_from_positive(a));
    let product = signed_multiply_positive(difference, fraction);
    return signed_add(signed_from_positive(a), product).magnitude;
}

fn fast_exp_negative(value: f32) -> f32 {
    if value > 25.0 { return 0.0; }
    if value == 25.0 { return pair_to_f32(U64Pair(exp_table[256u].x, exp_table[256u].y)); }
    // Pinned VLFeat keeps the 257-entry exp table and interpolation in double
    // precision, then rounds once when assigning to its float gradient/image.
    // 10.24 is encoded as the exact pinned binary64 value.
    let scale = U64Pair(0x47ae147bu, 0x40247ae1u);
    let coordinate = pair_multiply_positive(pair_from_f32(value), scale);
    let index = min(pair_floor_u32(coordinate), 255u);
    let fraction = pair_subtract_positive(coordinate, pair_from_u32(index));
    let a = U64Pair(exp_table[index].x, exp_table[index].y);
    let b = U64Pair(exp_table[index + 1u].x, exp_table[index + 1u].y);
    let difference = pair_subtract_positive(a, b);
    let product = pair_multiply_positive(fraction, difference);
    return pair_to_f32(pair_subtract_positive(a, product));
}

// DEBUG_ONLY_BEGIN
fn capture_histogram_stage(base: u32, stage: u32, histogram: array<f32, 128>) {
    for (var index = 0u; index < 128u; index += 1u) {
        debug_data[base + stage * 128u + index] = bitcast<u32>(histogram[index]);
    }
}
// DEBUG_ONLY_END

fn fast_atan2(y: f32, x: f32) -> f32 {
    let absolute_y = abs(y) + EPSILON_F;
    var ratio: f32;
    var angle: f32;
    if x >= 0.0 {
        ratio = (x - absolute_y) / (x + absolute_y);
        angle = PI / 4.0;
    } else {
        ratio = (x + absolute_y) / (absolute_y - x);
        angle = 3.0 * PI / 4.0;
    }
    angle += (0.1821 * ratio * ratio - 0.9675) * ratio;
    if y < 0.0 { return -angle; }
    return angle;
}

fn vlfeat_gradient_angle(gy: f32, gx: f32) -> f32 {
    let raw = fast_atan2(gy, gx);
    // `vl_sift_update_gradient` adds the float atan result to `2*VL_PI`;
    // because VL_PI is an unsuffixed double literal, the addition occurs in
    // binary64 and rounds once when passed to `vl_mod_2pi_f(float)`. Preserve
    // that conversion with integer-pair arithmetic; Metal may reassociate
    // floating error-free transforms under its default fast-math mode.
    let two_pi = U64Pair(0x54442d18u, 0x401921fbu);
    let absolute_raw = pair_from_f32(abs(raw));
    var promoted = two_pi;
    if raw < 0.0 {
        promoted = pair_subtract_positive(two_pi, absolute_raw);
    } else {
        promoted = pair_add_positive(absolute_raw, two_pi);
    }
    return mod_2pi(pair_to_f32(promoted));
}

// DEBUG_ONLY_BEGIN
fn debug_fast_sqrt_steps(value: f32) -> vec3<f32> {
    var estimate = bitcast<f32>(0x5f3759dfu - (bitcast<u32>(value) >> 1u));
    let seed = estimate;
    let half = 0.5 * value;
    estimate = estimate * (1.5 - half * estimate * estimate);
    let first = estimate;
    estimate = estimate * (1.5 - half * estimate * estimate);
    return vec3<f32>(seed, first, estimate);
}

fn debug_fast_atan2_steps(y: f32, x: f32) -> vec4<f32> {
    let absolute_y = abs(y) + EPSILON_F;
    var ratio: f32;
    var angle: f32;
    if x >= 0.0 {
        ratio = (x - absolute_y) / (x + absolute_y);
        angle = PI / 4.0;
    } else {
        ratio = (x + absolute_y) / (absolute_y - x);
        angle = 3.0 * PI / 4.0;
    }
    let base = angle;
    let correction = (0.1821 * ratio * ratio - 0.9675) * ratio;
    angle += correction;
    if y < 0.0 { angle = -angle; }
    return vec4<f32>(ratio, base, correction, angle);
}
// DEBUG_ONLY_END

fn mod_2pi(value: f32) -> f32 {
    var angle = value;
    while angle > TWO_PI { angle -= TWO_PI; }
    while angle < 0.0 { angle += TWO_PI; }
    return angle;
}

fn gradient_components(x: i32, y: i32) -> vec4<f32> {
    let width = i32(params.image.x);
    let height = i32(params.image.y);
    let center = textureLoad(gaussian, vec2<i32>(x, y), 0).r;
    var gx: f32;
    var gy: f32;
    if x == 0 {
        gx = textureLoad(gaussian, vec2<i32>(1, y), 0).r - center;
    } else if x == width - 1 {
        gx = center - textureLoad(gaussian, vec2<i32>(x - 1, y), 0).r;
    } else {
        gx = 0.5 * (textureLoad(gaussian, vec2<i32>(x + 1, y), 0).r
            - textureLoad(gaussian, vec2<i32>(x - 1, y), 0).r);
    }
    if y == 0 {
        gy = textureLoad(gaussian, vec2<i32>(x, 1), 0).r - center;
    } else if y == height - 1 {
        gy = center - textureLoad(gaussian, vec2<i32>(x, y - 1), 0).r;
    } else {
        gy = 0.5 * (textureLoad(gaussian, vec2<i32>(x, y + 1), 0).r
            - textureLoad(gaussian, vec2<i32>(x, y - 1), 0).r);
    }
    // Pinned OpenMVG's ARM64 release code emits `gy*gy` rounded first,
    // then `fma(gx, gx, gy*gy)`. Metal otherwise contracts the written sum
    // in the opposite order, changing VLFeat's fast-sqrt input by an ULP.
    let magnitude = sift_fast_sqrt(fma(gx, gx, gy * gy));
    let angle = vlfeat_gradient_angle(gy, gx);
    return vec4<f32>(gx, gy, magnitude, angle);
}

fn gradient_at(x: i32, y: i32) -> vec2<f32> {
    let components = gradient_components(x, y);
    return vec2<f32>(components.z, components.w);
}

fn floor_i(value: f32) -> i32 {
    return i32(floor(value));
}

fn encode_descriptor(
    x: f32,
    y: f32,
    sigma: f32,
    angle0: f32,
    xi: i32,
    yi: i32,
    width: i32,
    height: i32,
    // DEBUG_ONLY_BEGIN
    debug_slot: u32,
    // DEBUG_ONLY_END
) -> array<u32, 32> {
    var histogram: array<f32, 128>;
    // DEBUG_ONLY_BEGIN
    let debug_base = debug_slot * DEBUG_WORDS_PER_ORIENTATION;
    var debug_sample_count = 0u;
    var debug_sample_overflow = 0u;
    // DEBUG_ONLY_END
    let sbp = 3.0 * sigma;
    let radius = i32(floor(1.4142135623730951 * sbp * 5.0 / 2.0 + 0.5));
    let cosine = cos(angle0);
    let sine = sin(angle0);
    for (var dy_i = max(-radius, 1 - yi); dy_i <= min(radius, height - yi - 2); dy_i += 1) {
        for (var dx_i = max(-radius, 1 - xi); dx_i <= min(radius, width - xi - 2); dx_i += 1) {
            let gradient_values = gradient_components(xi + dx_i, yi + dy_i);
            let gradient = vec2<f32>(gradient_values.z, gradient_values.w);
            let theta = mod_2pi(gradient.y - angle0);
            let displacement_x = f32(xi + dx_i) - x;
            let displacement_y = f32(yi + dy_i) - y;
            let nx = (cosine * displacement_x + sine * displacement_y) / sbp;
            let ny = (-sine * displacement_x + cosine * displacement_y) / sbp;
            let nt = 8.0 * theta / TWO_PI;
            let window = fast_exp_negative((nx * nx + ny * ny) / 8.0);
            let bin_x = floor_i(nx - 0.5);
            let bin_y = floor_i(ny - 0.5);
            let bin_t = floor_i(nt);
            let fraction_x = nx - (f32(bin_x) + 0.5);
            let fraction_y = ny - (f32(bin_y) + 0.5);
            let fraction_t = nt - f32(bin_t);
            for (var add_x = 0; add_x < 2; add_x += 1) {
                for (var add_y = 0; add_y < 2; add_y += 1) {
                    for (var add_t = 0; add_t < 2; add_t += 1) {
                        let target_x = bin_x + add_x;
                        let target_y = bin_y + add_y;
                        if target_x < -2 || target_x >= 2 || target_y < -2 || target_y >= 2 { continue; }
                        var target_t = (bin_t + add_t) % 8;
                        if target_t < 0 { target_t += 8; }
                        let weight = window * gradient.x
                            * abs(1.0 - f32(add_x) - fraction_x)
                            * abs(1.0 - f32(add_y) - fraction_y)
                            * abs(1.0 - f32(add_t) - fraction_t);
                        let index = u32((target_y + 2) * 32 + (target_x + 2) * 8 + target_t);
                        // DEBUG_ONLY_BEGIN
                        let debug_target = select(49u, 97u, debug_slot == 0u);
                        if DEBUG_CAPTURE && (debug_slot == 0u || debug_slot == 4u) && index == debug_target {
                            if debug_sample_count < DEBUG_SAMPLE_CAP {
                                let squared = fma(
                                    gradient_values.x,
                                    gradient_values.x,
                                    gradient_values.y * gradient_values.y,
                                );
                                let sqrt_steps = debug_fast_sqrt_steps(squared);
                                let atan_steps = debug_fast_atan2_steps(gradient_values.y, gradient_values.x);
                                let sample_base = debug_base + DEBUG_STAGE_WORDS + DEBUG_SAMPLE_HEADER_WORDS
                                    + debug_sample_count * DEBUG_SAMPLE_WORDS;
                                debug_data[sample_base + 0u] = bitcast<u32>(dx_i);
                                debug_data[sample_base + 1u] = bitcast<u32>(dy_i);
                                debug_data[sample_base + 2u] = bitcast<u32>(gradient_values.x);
                                debug_data[sample_base + 3u] = bitcast<u32>(gradient_values.y);
                                debug_data[sample_base + 4u] = bitcast<u32>(squared);
                                debug_data[sample_base + 5u] = bitcast<u32>(sqrt_steps.x);
                                debug_data[sample_base + 6u] = bitcast<u32>(sqrt_steps.y);
                                debug_data[sample_base + 7u] = bitcast<u32>(sqrt_steps.z);
                                debug_data[sample_base + 8u] = bitcast<u32>(gradient.x);
                                debug_data[sample_base + 9u] = bitcast<u32>(atan_steps.x);
                                debug_data[sample_base + 10u] = bitcast<u32>(atan_steps.y);
                                debug_data[sample_base + 11u] = bitcast<u32>(atan_steps.z);
                                debug_data[sample_base + 12u] = bitcast<u32>(atan_steps.w);
                                debug_data[sample_base + 13u] = bitcast<u32>(gradient.y);
                                debug_data[sample_base + 14u] = bitcast<u32>(theta);
                                debug_data[sample_base + 15u] = bitcast<u32>(nx);
                                debug_data[sample_base + 16u] = bitcast<u32>(ny);
                                debug_data[sample_base + 17u] = bitcast<u32>(nt);
                                debug_data[sample_base + 18u] = bitcast<u32>(window);
                                debug_data[sample_base + 19u] = bitcast<u32>(fraction_x);
                                debug_data[sample_base + 20u] = bitcast<u32>(fraction_y);
                                debug_data[sample_base + 21u] = bitcast<u32>(fraction_t);
                                debug_data[sample_base + 22u] = bitcast<u32>(weight);
                                debug_sample_count += 1u;
                            } else {
                                debug_sample_overflow = 1u;
                            }
                        }
                        // DEBUG_ONLY_END
                        histogram[index] += weight;
                    }
                }
            }
        }
    }

    // DEBUG_ONLY_BEGIN
    if DEBUG_CAPTURE && debug_slot != 0xffffffffu { capture_histogram_stage(debug_base, 0u, histogram); }
    // DEBUG_ONLY_END

    var norm_squared = 0.0;
    for (var index = 0u; index < 128u; index += 1u) {
        norm_squared += histogram[index] * histogram[index];
    }
    let norm = sift_fast_sqrt(norm_squared) + EPSILON_F;
    for (var index = 0u; index < 128u; index += 1u) {
        histogram[index] /= norm;
    }
    // DEBUG_ONLY_BEGIN
    if DEBUG_CAPTURE && debug_slot != 0xffffffffu { capture_histogram_stage(debug_base, 1u, histogram); }
    // DEBUG_ONLY_END
    for (var index = 0u; index < 128u; index += 1u) {
        histogram[index] = min(histogram[index], 0.2);
    }
    // DEBUG_ONLY_BEGIN
    if DEBUG_CAPTURE && debug_slot != 0xffffffffu { capture_histogram_stage(debug_base, 2u, histogram); }
    // DEBUG_ONLY_END
    norm_squared = 0.0;
    for (var index = 0u; index < 128u; index += 1u) {
        norm_squared += histogram[index] * histogram[index];
    }
    let second_norm = sift_fast_sqrt(norm_squared) + EPSILON_F;
    var sum = 0.0;
    for (var index = 0u; index < 128u; index += 1u) {
        histogram[index] /= second_norm;
        sum += histogram[index];
    }
    // DEBUG_ONLY_BEGIN
    if DEBUG_CAPTURE && debug_slot != 0xffffffffu {
        capture_histogram_stage(debug_base, 3u, histogram);
        debug_data[debug_base + 768u] = bitcast<u32>(sum);
        debug_data[debug_base + DEBUG_STAGE_WORDS] = debug_sample_count;
        debug_data[debug_base + DEBUG_STAGE_WORDS + 1u] = debug_sample_overflow;
    }
    // DEBUG_ONLY_END

    var packed: array<u32, 32>;
    if sum > 0.0 {
        for (var index = 0u; index < 128u; index += 1u) {
            let ratio = histogram[index] / sum;
            let root = sqrt(ratio);
            // DEBUG_ONLY_BEGIN
            if DEBUG_CAPTURE && debug_slot != 0xffffffffu {
                debug_data[debug_base + 512u + index] = bitcast<u32>(ratio);
                debug_data[debug_base + 640u + index] = bitcast<u32>(root);
            }
            // DEBUG_ONLY_END
            let byte_value = u32(clamp(512.0 * root, 0.0, 255.0));
            let word_index = index / 4u;
            let shift = (index % 4u) * 8u;
            packed[word_index] |= byte_value << shift;
        }
    }
    return packed;
}

@compute @workgroup_size(64, 1, 1)
fn orientation_descriptor(@builtin(global_invocation_id) gid: vec3<u32>) {
    let keypoint_index = gid.x;
    if keypoint_index >= params.image.z { return; }
    let keypoint = keypoints[keypoint_index];
    if keypoint.octave != params.image.w || keypoint.scale != params.selection.x { return; }

    // DEBUG_ONLY_BEGIN
    var debug_slot = 0xffffffffu;
    if DEBUG_CAPTURE && keypoint_index == params.debug_targets.x {
        debug_slot = 0u;
    } else if DEBUG_CAPTURE && keypoint_index == params.debug_targets.y {
        debug_slot = 4u;
    }
    // DEBUG_ONLY_END

    let delta = f32(1u << keypoint.octave);
    let x = keypoint.x / delta;
    let y = keypoint.y / delta;
    let sigma = keypoint.sigma / delta;
    let xi = i32(floor(x + 0.5));
    let yi = i32(floor(y + 0.5));
    let sigma_window = 1.5 * sigma;
    let window_radius = max(i32(floor(3.0 * sigma_window)), 1);
    if xi < 0 || xi >= i32(params.image.x) || yi < 0 || yi >= i32(params.image.y) { return; }

    var histogram: array<f32, 36>;
    for (var dy = max(-window_radius, -yi); dy <= min(window_radius, i32(params.image.y) - 1 - yi); dy += 1) {
        for (var dx = max(-window_radius, -xi); dx <= min(window_radius, i32(params.image.x) - 1 - xi); dx += 1) {
            let offset_x = f32(xi + dx) - x;
            let offset_y = f32(yi + dy) - y;
            let radius_squared = offset_x * offset_x + offset_y * offset_y;
            if radius_squared >= f32(window_radius * window_radius) + 0.6 { continue; }
            let gradient = gradient_at(xi + dx, yi + dy);
            let weight = fast_exp_negative(radius_squared / (2.0 * sigma_window * sigma_window));
            let fractional_bin = 36.0 * gradient.y / TWO_PI;
            let bin = i32(floor(fractional_bin - 0.5));
            let bin_fraction = fractional_bin - f32(bin) - 0.5;
            let lower_bin = (bin % 36 + 36) % 36;
            let upper_bin = (lower_bin + 1) % 36;
            histogram[u32(lower_bin)] += (1.0 - bin_fraction) * gradient.x * weight;
            histogram[u32(upper_bin)] += bin_fraction * gradient.x * weight;
        }
    }
    for (var iteration = 0u; iteration < 6u; iteration += 1u) {
        var smoothed: array<f32, 36>;
        for (var index = 0u; index < 36u; index += 1u) {
            let previous = (index + 35u) % 36u;
            let next = (index + 1u) % 36u;
            smoothed[index] = (histogram[previous] + histogram[index] + histogram[next]) / 3.0;
        }
        histogram = smoothed;
    }
    var maximum = 0.0;
    for (var index = 0u; index < 36u; index += 1u) { maximum = max(maximum, histogram[index]); }

    var orientation_slot = 0u;
    for (var index = 0u; index < 36u; index += 1u) {
        let previous = (index + 35u) % 36u;
        let next = (index + 1u) % 36u;
        let peak = histogram[index];
        if peak <= 0.8 * maximum || peak <= histogram[previous] || peak <= histogram[next] { continue; }
        let denominator = histogram[next] + histogram[previous] - 2.0 * peak;
        let interpolation = -0.5 * (histogram[next] - histogram[previous]) / denominator;
        let angle = TWO_PI * (f32(index) + interpolation + 0.5) / 36.0;
        let record_index = keypoint_index * 4u + orientation_slot;
        // DEBUG_ONLY_BEGIN
        var debug_slot = 0xffffffffu;
        if DEBUG_CAPTURE && keypoint_index == params.debug_targets.x {
            debug_slot = orientation_slot;
        } else if DEBUG_CAPTURE && keypoint_index == params.debug_targets.y {
            debug_slot = 4u + orientation_slot;
        }
        // DEBUG_ONLY_END
        let descriptor = encode_descriptor(x, y, sigma, angle, xi, yi,
            i32(params.image.x), i32(params.image.y),
            // DEBUG_ONLY_BEGIN
            debug_slot,
            // DEBUG_ONLY_END
        );
        features[record_index].angle = angle;
        features[record_index].valid = 1u;
        for (var word = 0u; word < 32u; word += 1u) {
            features[record_index].descriptor[word] = descriptor[word];
        }
        orientation_slot += 1u;
        if orientation_slot >= 4u { return; }
    }
}

@compute @workgroup_size(64, 1, 1)
fn orientation_descriptor_parallel(
    @builtin(workgroup_id) workgroup: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
) {
    let keypoint_index = workgroup.x + workgroup.y * params.selection.z;
    let lane = local.x;
    if keypoint_index >= params.image.z { return; }
    let keypoint = keypoints[keypoint_index];
    if keypoint.octave != params.image.w || keypoint.scale != params.selection.x { return; }

    let delta = f32(1u << keypoint.octave);
    let x = keypoint.x / delta;
    let y = keypoint.y / delta;
    let sigma = keypoint.sigma / delta;
    let xi = i32(floor(x + 0.5));
    let yi = i32(floor(y + 0.5));
    if xi < 0 || xi >= i32(params.image.x) || yi < 0 || yi >= i32(params.image.y) { return; }

    // DEBUG_ONLY_BEGIN
    var debug_slot = 0xffffffffu;
    if DEBUG_CAPTURE && keypoint_index == params.debug_targets.x {
        debug_slot = 0u;
    } else if DEBUG_CAPTURE && keypoint_index == params.debug_targets.y {
        debug_slot = 4u;
    }
    // DEBUG_ONLY_END

    if lane == 0u {
        cooperative_angle_count = 0u;
        let octave = keypoint.octave;
        cooperative_orientation_x = pair_unscale_pow2(pair_from_f32(keypoint.x), octave);
        cooperative_orientation_y = pair_unscale_pow2(pair_from_f32(keypoint.y), octave);
        let sigma = pair_unscale_pow2(pair_from_f32(keypoint.sigma), octave);
        cooperative_orientation_sigma_window = pair_multiply_positive(
            sigma, U64Pair(0u, 0x3ff80000u), // exact 1.5
        );
        let one = pair_from_u32(1u);
        let two = pair_from_u32(2u);
        let three = pair_from_u32(3u);
        let two_pi = U64Pair(0x54442d18u, 0x401921fbu);
        let radius_real = pair_multiply_positive(three, cooperative_orientation_sigma_window);
        cooperative_orientation_window_radius = max(i32(pair_floor_u32(radius_real)), 1);
        let sigma_squared = pair_multiply_positive(
            cooperative_orientation_sigma_window,
            cooperative_orientation_sigma_window,
        );
        let radial_denominator = pair_multiply_positive(two, sigma_squared);
        cooperative_orientation_radial_reciprocal = pair_divide_positive(one, radial_denominator);
        cooperative_orientation_bin_reciprocal = pair_divide_positive(one, two_pi);
        cooperative_orientation_circular_limit = pair_add_positive(
            pair_from_u32(u32(
                cooperative_orientation_window_radius * cooperative_orientation_window_radius,
            )),
            U64Pair(0x33333333u, 0x3fe33333u), // nearest binary64 0.6
        );
        for (var index = 0u; index < 36u; index += 1u) {
            cooperative_orientation_histogram[index] = pair_zero();
        }
    }
    workgroupBarrier();

    let orientation_half = pair_from_f32(0.5);
    let orientation_one = pair_from_u32(1u);
    let orientation_thirty_six = pair_from_u32(36u);
    let orientation_window_radius = cooperative_orientation_window_radius;
    let orientation_dx_min = max(-orientation_window_radius, -xi);
    let orientation_dx_max = min(orientation_window_radius, i32(params.image.x) - 1 - xi);
    let orientation_dy_min = max(-orientation_window_radius, -yi);
    let orientation_dy_max = min(orientation_window_radius, i32(params.image.y) - 1 - yi);
    let orientation_sample_width = max(orientation_dx_max - orientation_dx_min + 1, 0);
    let orientation_sample_height = max(orientation_dy_max - orientation_dy_min + 1, 0);
    let orientation_sample_count = u32(orientation_sample_width * orientation_sample_height);
    for (var tile_start = 0u; tile_start < orientation_sample_count; tile_start += 64u) {
        let sample_index = tile_start + lane;
        cooperative_orientation_lower_bins[lane] = 0xffffffffu;
        cooperative_orientation_upper_bins[lane] = 0xffffffffu;
        cooperative_orientation_lower_values[lane] = pair_zero();
        cooperative_orientation_upper_values[lane] = pair_zero();
        if sample_index < orientation_sample_count {
            let dy = orientation_dy_min + i32(sample_index / u32(orientation_sample_width));
            let dx = orientation_dx_min + i32(sample_index % u32(orientation_sample_width));
            let offset_x = signed_subtract_positive(
                pair_from_u32(u32(xi + dx)), cooperative_orientation_x,
            );
            let offset_y = signed_subtract_positive(
                pair_from_u32(u32(yi + dy)), cooperative_orientation_y,
            );
            let radius_squared = pair_add_positive(
                pair_multiply_positive(offset_x.magnitude, offset_x.magnitude),
                pair_multiply_positive(offset_y.magnitude, offset_y.magnitude),
            );
            if pair_less_positive(radius_squared, cooperative_orientation_circular_limit) {
                let gradient = gradient_at(xi + dx, yi + dy);
                let exponent = pair_multiply_positive(
                    radius_squared, cooperative_orientation_radial_reciprocal,
                );
                let weight = fast_expn_binary64(exponent);
                let fractional_bin = pair_multiply_positive(
                    pair_multiply_positive(
                        orientation_thirty_six, pair_from_f32(gradient.y),
                    ),
                    cooperative_orientation_bin_reciprocal,
                );
                let half_shifted_bin = signed_subtract_positive(fractional_bin, orientation_half);
                var bin: i32;
                if half_shifted_bin.negative != 0u {
                    bin = -1;
                } else {
                    bin = i32(pair_floor_u32(half_shifted_bin.magnitude));
                }
                var bin_fraction: U64Pair;
                if bin < 0 {
                    bin_fraction = pair_add_positive(fractional_bin, orientation_half);
                } else {
                    bin_fraction = pair_subtract_positive(
                        pair_subtract_positive(fractional_bin, pair_from_u32(u32(bin))),
                        orientation_half,
                    );
                }
                let lower_bin = u32((bin % 36 + 36) % 36);
                let lower_fraction = pair_subtract_positive(orientation_one, bin_fraction);
                cooperative_orientation_lower_bins[lane] = lower_bin;
                cooperative_orientation_upper_bins[lane] = (lower_bin + 1u) % 36u;
                cooperative_orientation_lower_values[lane] = pair_multiply_positive(
                    pair_multiply_positive(lower_fraction, pair_from_f32(gradient.x)), weight,
                );
                cooperative_orientation_upper_values[lane] = pair_multiply_positive(
                    pair_multiply_positive(bin_fraction, pair_from_f32(gradient.x)), weight,
                );
            }
        }
        workgroupBarrier();
        if lane < 36u {
            var bin_value = cooperative_orientation_histogram[lane];
            for (var sample_lane = 0u; sample_lane < 64u; sample_lane += 1u) {
                // Each sample contributes to distinct neighboring bins. For
                // a particular bin there is at most one contribution per
                // sample, so this preserves its serial accumulation order.
                if cooperative_orientation_lower_bins[sample_lane] == lane {
                    bin_value = pair_add_positive(
                        bin_value, cooperative_orientation_lower_values[sample_lane],
                    );
                }
                if cooperative_orientation_upper_bins[sample_lane] == lane {
                    bin_value = pair_add_positive(
                        bin_value, cooperative_orientation_upper_values[sample_lane],
                    );
                }
            }
            cooperative_orientation_histogram[lane] = bin_value;
        }
        workgroupBarrier();
    }

    if lane == 0u {
        let half = orientation_half;
        let one = orientation_one;
        let two = pair_from_u32(2u);
        let thirty_six = orientation_thirty_six;
        let two_pi = U64Pair(0x54442d18u, 0x401921fbu);
        var orientation_histogram: array<U64Pair, 36>;
        for (var index = 0u; index < 36u; index += 1u) {
            orientation_histogram[index] = cooperative_orientation_histogram[index];
        }
        for (var iteration = 0u; iteration < 6u; iteration += 1u) {
            let first = orientation_histogram[0u];
            var previous_value = orientation_histogram[35u];
            for (var index = 0u; index < 36u; index += 1u) {
                if index == 35u {
                    orientation_histogram[index] = pair_divide_by_three(
                        pair_add_positive(pair_add_positive(previous_value, orientation_histogram[index]), first),
                    );
                } else {
                    let current = orientation_histogram[index];
                    let next = orientation_histogram[index + 1u];
                    let smoothed = pair_divide_by_three(
                        pair_add_positive(pair_add_positive(previous_value, current), next),
                    );
                    previous_value = current;
                    orientation_histogram[index] = smoothed;
                }
            }
        }
        var maximum = pair_zero();
        for (var index = 0u; index < 36u; index += 1u) {
            if pair_less_positive(maximum, orientation_histogram[index]) {
                maximum = orientation_histogram[index];
            }
        }
        let peak_threshold = pair_multiply_positive(maximum, U64Pair(0x9999999au, 0x3fe99999u)); // exact binary64 0.8
        for (var index = 0u; index < 36u; index += 1u) {
            let previous = (index + 35u) % 36u;
            let next = (index + 1u) % 36u;
            let peak = orientation_histogram[index];
            if !pair_less_positive(peak_threshold, peak)
                || !pair_less_positive(orientation_histogram[previous], peak)
                || !pair_less_positive(orientation_histogram[next], peak) { continue; }
            let peak_twice = pair_multiply_positive(two, peak);
            let denominator = signed_subtract(
                signed_from_positive(pair_add_positive(orientation_histogram[next], orientation_histogram[previous])),
                signed_from_positive(peak_twice),
            );
            let numerator = signed_subtract_positive(
                orientation_histogram[next], orientation_histogram[previous],
            );
            var interpolation = signed_divide(numerator, denominator);
            if !pair_is_zero(interpolation.magnitude) {
                interpolation.negative = 1u - interpolation.negative;
            }
            interpolation = signed_multiply_positive(interpolation, half);
            var bin_position = signed_add(signed_from_positive(pair_from_u32(index)), interpolation);
            bin_position = signed_add_positive(bin_position, half);
            let angle = signed_divide(
                signed_multiply_positive(bin_position, two_pi),
                signed_from_positive(thirty_six),
            );
            cooperative_angles[cooperative_angle_count] = signed_to_f32(angle);
            cooperative_angle_count += 1u;
            if cooperative_angle_count >= 4u { break; }
        }
    }
    workgroupBarrier();

    for (var orientation_slot = 0u; orientation_slot < cooperative_angle_count; orientation_slot += 1u) {
        if lane == 0u {
            for (var index = 0u; index < 128u; index += 1u) {
                cooperative_histogram[index] = 0.0;
            }
        }
        workgroupBarrier();

        let angle = cooperative_angles[orientation_slot];
        let sbp = 3.0 * sigma;
        let radius = i32(floor(1.4142135623730951 * sbp * 5.0 / 2.0 + 0.5));
        let cosine = cos(angle);
        let sine = sin(angle);
        let dx_min = max(-radius, 1 - xi);
        let dx_max = min(radius, i32(params.image.x) - xi - 2);
        let dy_min = max(-radius, 1 - yi);
        let dy_max = min(radius, i32(params.image.y) - yi - 2);
        let sample_width = max(dx_max - dx_min + 1, 0);
        let sample_height = max(dy_max - dy_min + 1, 0);
        let sample_count = u32(sample_width * sample_height);
        // DEBUG_ONLY_BEGIN
        if lane == 0u && debug_slot != 0xffffffffu {
            let debug_base = (debug_slot + orientation_slot) * DEBUG_WORDS_PER_ORIENTATION;
            debug_data[debug_base + DEBUG_STAGE_WORDS] = sample_count;
            debug_data[debug_base + DEBUG_STAGE_WORDS + 1u] = 0u;
        }
        workgroupBarrier();
        // DEBUG_ONLY_END
        for (var tile_start = 0u; tile_start < sample_count; tile_start += 64u) {
            let sample_index = tile_start + lane;
            for (var contribution = 0u; contribution < 8u; contribution += 1u) {
                cooperative_bins[lane * 8u + contribution] = 0xffffffffu;
                cooperative_weights[lane * 8u + contribution] = 0.0;
            }
            if sample_index < sample_count {
                let dy = dy_min + i32(sample_index / u32(sample_width));
                let dx = dx_min + i32(sample_index % u32(sample_width));
                let gradient_values = gradient_components(xi + dx, yi + dy);
                let theta = mod_2pi(gradient_values.w - angle);
                let displacement_x = f32(xi + dx) - x;
                let displacement_y = f32(yi + dy) - y;
                let nx = (cosine * displacement_x + sine * displacement_y) / sbp;
                let ny = (-sine * displacement_x + cosine * displacement_y) / sbp;
                let nt = 8.0 * theta / TWO_PI;
                let window = fast_exp_negative((nx * nx + ny * ny) / 8.0);
                let bin_x = floor_i(nx - 0.5);
                let bin_y = floor_i(ny - 0.5);
                let bin_t = floor_i(nt);
                let fraction_x = nx - (f32(bin_x) + 0.5);
                let fraction_y = ny - (f32(bin_y) + 0.5);
                let fraction_t = nt - f32(bin_t);
                var contribution = 0u;
                for (var add_x = 0; add_x < 2; add_x += 1) {
                    for (var add_y = 0; add_y < 2; add_y += 1) {
                        for (var add_t = 0; add_t < 2; add_t += 1) {
                            let target_x = bin_x + add_x;
                            let target_y = bin_y + add_y;
                            if target_x < -2 || target_x >= 2 || target_y < -2 || target_y >= 2 { continue; }
                            var target_t = (bin_t + add_t) % 8;
                            if target_t < 0 { target_t += 8; }
                            let weight = window * gradient_values.z
                                * abs(1.0 - f32(add_x) - fraction_x)
                                * abs(1.0 - f32(add_y) - fraction_y)
                                * abs(1.0 - f32(add_t) - fraction_t);
                            let bin_index = u32((target_y + 2) * 32 + (target_x + 2) * 8 + target_t);
                            // DEBUG_ONLY_BEGIN
                            let debug_target = select(49u, 97u, debug_slot == 0u);
                            if DEBUG_CAPTURE && debug_slot != 0xffffffffu
                                && sample_index < DEBUG_SAMPLE_CAP && bin_index == debug_target {
                                let debug_base = debug_slot * DEBUG_WORDS_PER_ORIENTATION
                                    + orientation_slot * DEBUG_WORDS_PER_ORIENTATION;
                                let sample_base = debug_base + DEBUG_STAGE_WORDS
                                    + DEBUG_SAMPLE_HEADER_WORDS + sample_index * DEBUG_SAMPLE_WORDS;
                                let squared = fma(gradient_values.x, gradient_values.x,
                                    gradient_values.y * gradient_values.y);
                                let sqrt_steps = debug_fast_sqrt_steps(squared);
                                let atan_steps = debug_fast_atan2_steps(gradient_values.y,
                                    gradient_values.x);
                                debug_data[sample_base + 0u] = bitcast<u32>(dx);
                                debug_data[sample_base + 1u] = bitcast<u32>(dy);
                                debug_data[sample_base + 2u] = bitcast<u32>(gradient_values.x);
                                debug_data[sample_base + 3u] = bitcast<u32>(gradient_values.y);
                                debug_data[sample_base + 4u] = bitcast<u32>(squared);
                                debug_data[sample_base + 5u] = bitcast<u32>(sqrt_steps.x);
                                debug_data[sample_base + 6u] = bitcast<u32>(sqrt_steps.y);
                                debug_data[sample_base + 7u] = bitcast<u32>(sqrt_steps.z);
                                debug_data[sample_base + 8u] = bitcast<u32>(gradient_values.z);
                                debug_data[sample_base + 9u] = bitcast<u32>(atan_steps.x);
                                debug_data[sample_base + 10u] = bitcast<u32>(atan_steps.y);
                                debug_data[sample_base + 11u] = bitcast<u32>(atan_steps.z);
                                debug_data[sample_base + 12u] = bitcast<u32>(atan_steps.w);
                                debug_data[sample_base + 13u] = bitcast<u32>(gradient_values.w);
                                debug_data[sample_base + 14u] = bitcast<u32>(theta);
                                debug_data[sample_base + 15u] = bitcast<u32>(nx);
                                debug_data[sample_base + 16u] = bitcast<u32>(ny);
                                debug_data[sample_base + 17u] = bitcast<u32>(nt);
                                debug_data[sample_base + 18u] = bitcast<u32>(window);
                                debug_data[sample_base + 19u] = bitcast<u32>(fraction_x);
                                debug_data[sample_base + 20u] = bitcast<u32>(fraction_y);
                                debug_data[sample_base + 21u] = bitcast<u32>(fraction_t);
                                debug_data[sample_base + 22u] = bitcast<u32>(weight);
                            }
                            // DEBUG_ONLY_END
                            cooperative_bins[lane * 8u + contribution] = bin_index;
                            cooperative_weights[lane * 8u + contribution] = weight;
                            contribution += 1u;
                        }
                    }
                }
            }
            workgroupBarrier();
            if lane == 0u {
                for (var sample_lane = 0u; sample_lane < 64u; sample_lane += 1u) {
                    for (var contribution = 0u; contribution < 8u; contribution += 1u) {
                        let scratch_index = sample_lane * 8u + contribution;
                        let bin_index = cooperative_bins[scratch_index];
                        if bin_index != 0xffffffffu {
                            cooperative_histogram[bin_index] += cooperative_weights[scratch_index];
                        }
                    }
                }
            }
            workgroupBarrier();
        }

        if lane == 0u {
            // DEBUG_ONLY_BEGIN
            let debug_base = debug_slot * DEBUG_WORDS_PER_ORIENTATION
                + orientation_slot * DEBUG_WORDS_PER_ORIENTATION;
            if DEBUG_CAPTURE && debug_slot != 0xffffffffu {
                capture_histogram_stage(debug_base, 0u, cooperative_histogram);
            }
            // DEBUG_ONLY_END
            var norm_squared = 0.0;
            for (var index = 0u; index < 128u; index += 1u) {
                norm_squared += cooperative_histogram[index] * cooperative_histogram[index];
            }
            let norm = sift_fast_sqrt(norm_squared) + EPSILON_F;
            for (var index = 0u; index < 128u; index += 1u) {
                cooperative_histogram[index] /= norm;
                // DEBUG_ONLY_BEGIN
                if DEBUG_CAPTURE && debug_slot != 0xffffffffu {
                    debug_data[debug_base + 128u + index] =
                        bitcast<u32>(cooperative_histogram[index]);
                }
                // DEBUG_ONLY_END
                cooperative_histogram[index] = min(cooperative_histogram[index], 0.2);
                // DEBUG_ONLY_BEGIN
                if DEBUG_CAPTURE && debug_slot != 0xffffffffu {
                    debug_data[debug_base + 256u + index] =
                        bitcast<u32>(cooperative_histogram[index]);
                }
                // DEBUG_ONLY_END
            }
            norm_squared = 0.0;
            for (var index = 0u; index < 128u; index += 1u) {
                norm_squared += cooperative_histogram[index] * cooperative_histogram[index];
            }
            let second_norm = sift_fast_sqrt(norm_squared) + EPSILON_F;
            var sum = 0.0;
            for (var index = 0u; index < 128u; index += 1u) {
                cooperative_histogram[index] /= second_norm;
                sum += cooperative_histogram[index];
                // DEBUG_ONLY_BEGIN
                if DEBUG_CAPTURE && debug_slot != 0xffffffffu {
                    debug_data[debug_base + 384u + index] =
                        bitcast<u32>(cooperative_histogram[index]);
                }
                // DEBUG_ONLY_END
            }
            // DEBUG_ONLY_BEGIN
            if DEBUG_CAPTURE && debug_slot != 0xffffffffu {
                debug_data[debug_base + 768u] = bitcast<u32>(sum);
            }
            // DEBUG_ONLY_END
            let record_index = keypoint_index * 4u + orientation_slot;
            for (var word_index = 0u; word_index < 32u; word_index += 1u) {
                var packed_word = 0u;
                if sum > 0.0 {
                    for (var byte_index = 0u; byte_index < 4u; byte_index += 1u) {
                        let index = word_index * 4u + byte_index;
                        let ratio = cooperative_histogram[index] / sum;
                        let byte_value = u32(clamp(512.0 * sqrt(ratio), 0.0, 255.0));
                        packed_word |= byte_value << (byte_index * 8u);
                    }
                }
                features[record_index].descriptor[word_index] = packed_word;
            }
            features[record_index].angle = angle;
            features[record_index].valid = 1u;
        }
        workgroupBarrier();
    }
}
"#;

#[derive(Clone, Debug, PartialEq)]
pub struct GpuVlFeatFeature {
    pub keypoint: VlFeatKeypoint,
    pub orientation: f32,
    pub descriptor: [u8; 128],
}

pub struct GpuVlFeatFeatureSet {
    context: Arc<GpuContext>,
    pub features: Vec<GpuVlFeatFeature>,
}

impl GpuVlFeatFeatureSet {
    pub fn context(&self) -> Arc<GpuContext> {
        self.context.clone()
    }
}

struct Pipeline {
    context: Arc<GpuContext>,
    pipeline: wgpu::ComputePipeline,
}

static PIPELINE: OnceLock<Mutex<Option<Arc<Pipeline>>>> = OnceLock::new();
static DEBUG_PIPELINE: OnceLock<Mutex<Option<Arc<Pipeline>>>> = OnceLock::new();
static PARALLEL_DEBUG_PIPELINE: OnceLock<Mutex<Option<Arc<Pipeline>>>> = OnceLock::new();

fn fail(code: &'static str, message: impl std::fmt::Display) -> crate::Error {
    error(code, "gpu-openmvg-vlfeat-features", &message.to_string())
}

fn feature_shader_source(debug_capture: bool) -> String {
    let mut source = String::with_capacity(FEATURES_WGSL.len());
    let mut rest = FEATURES_WGSL;
    while let Some(begin) = rest.find("// DEBUG_ONLY_BEGIN\n") {
        let (prefix, marked) = rest.split_at(begin);
        source.push_str(prefix);
        let marked = &marked["// DEBUG_ONLY_BEGIN\n".len()..];
        let end = marked
            .find("// DEBUG_ONLY_END\n")
            .expect("paired debug shader marker");
        if debug_capture {
            source.push_str(&marked[..end]);
        }
        rest = &marked[end + "// DEBUG_ONLY_END\n".len()..];
    }
    source.push_str(rest);
    if debug_capture {
        source.replace(
            "const DEBUG_CAPTURE: bool = false;",
            "const DEBUG_CAPTURE: bool = true;",
        )
    } else {
        source
    }
}

fn fast_exp_table_data() -> Vec<[u32; 2]> {
    (0..=256)
        .map(|index| {
            let exact = (-(f64::from(index) * (25.0 / 256.0))).exp();
            let bits = exact.to_bits();
            [bits as u32, (bits >> 32) as u32]
        })
        .collect()
}

fn keypoint_dispatch_grid(count: u32, max_workgroups_per_dimension: u32) -> Result<(u32, u32)> {
    if count == 0 {
        return Ok((0, 0));
    }
    if max_workgroups_per_dimension == 0 {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "GPU reports no compute workgroup capacity",
        ));
    }
    let x = count.min(max_workgroups_per_dimension);
    let y = count.div_ceil(x);
    if y > max_workgroups_per_dimension {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "VLFeat keypoint dispatch exceeds the device workgroup grid; refusing truncation",
        ));
    }
    Ok((x, y))
}

/// Compute VLFeat's orientation peaks and RootSIFT byte descriptors. The
/// result remains separate from Camera until its output is checked against
/// pinned OpenMVG `-m SIFT` features and descriptors.
pub fn compute_features(
    scale_space: &GpuSiftScaleSpace,
    keypoints: &GpuVlFeatKeypoints,
    cancelled: &dyn Fn() -> bool,
) -> Result<GpuVlFeatFeatureSet> {
    compute_features_impl(scale_space, keypoints, cancelled, None, false)
        .map(|(features, _)| features)
}

#[cfg(test)]
fn compute_features_with_debug(
    scale_space: &GpuSiftScaleSpace,
    keypoints: &GpuVlFeatKeypoints,
    cancelled: &dyn Fn() -> bool,
    debug_keypoints: [u32; 2],
) -> Result<(GpuVlFeatFeatureSet, Vec<f32>)> {
    compute_features_impl(
        scale_space,
        keypoints,
        cancelled,
        Some(debug_keypoints),
        false,
    )
}

#[cfg(test)]
fn compute_features_with_parallel_debug(
    scale_space: &GpuSiftScaleSpace,
    keypoints: &GpuVlFeatKeypoints,
    cancelled: &dyn Fn() -> bool,
    debug_keypoints: [u32; 2],
) -> Result<(GpuVlFeatFeatureSet, Vec<f32>)> {
    compute_features_impl(
        scale_space,
        keypoints,
        cancelled,
        Some(debug_keypoints),
        true,
    )
}

fn compute_features_impl(
    scale_space: &GpuSiftScaleSpace,
    keypoints: &GpuVlFeatKeypoints,
    cancelled: &dyn Fn() -> bool,
    debug_keypoints: Option<[u32; 2]>,
    parallel_debug: bool,
) -> Result<(GpuVlFeatFeatureSet, Vec<f32>)> {
    if !scale_space.is_vlfeat() || !Arc::ptr_eq(&scale_space.context(), &keypoints.context()) {
        return Err(fail(
            "INVALID_VALUE",
            "feature inputs must share the VLFeat GPU scale-space context",
        ));
    }
    let context = scale_space.context();
    let count = u32::try_from(keypoints.keypoints.len())
        .map_err(|_| fail("LIMIT_EXCEEDED", "VLFeat keypoint count exceeds u32"))?;
    if count == 0 {
        return Ok((
            GpuVlFeatFeatureSet {
                context,
                features: Vec::new(),
            },
            Vec::new(),
        ));
    }
    let feature_count = count
        .checked_mul(4)
        .ok_or_else(|| fail("LIMIT_EXCEEDED", "feature count overflow"))?;
    if keypoints.keypoints.len() > KEYPOINT_CAP {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "VLFeat keypoint cap exceeded; refusing truncation",
        ));
    }
    let input_bytes = u64::from(count) * (KEYPOINT_WORDS as u64) * 4;
    let output_bytes = u64::from(feature_count) * (RECORD_WORDS as u64) * 4;
    let limits = context.device.limits();
    if limits.max_compute_workgroup_storage_size < ORIENTATION_WORKGROUP_STORAGE_BYTES {
        return Err(fail(
            "GPU_LIMIT_EXCEEDED",
            "VLFeat orientation workgroup scratch exceeds the device storage limit",
        ));
    }
    if input_bytes > limits.max_storage_buffer_binding_size
        || output_bytes > limits.max_storage_buffer_binding_size
        || output_bytes > limits.max_buffer_size
    {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "VLFeat feature buffer exceeds device bounds; refusing truncation",
        ));
    }
    if cancelled() {
        return Err(fail("CANCELLED", "VLFeat feature extraction cancelled"));
    }
    let (dispatch_x, dispatch_y) =
        keypoint_dispatch_grid(count, limits.max_compute_workgroups_per_dimension)?;
    let output_staging_bytes = output_bytes;
    let debug_bytes = if debug_keypoints.is_some() {
        (2 * 4 * DEBUG_WORDS_PER_ORIENTATION * 4) as u64
    } else {
        4
    };
    let readback_bytes = output_staging_bytes
        + if debug_keypoints.is_some() {
            debug_bytes
        } else {
            0
        };
    let scratch_bytes =
        input_bytes + output_bytes + debug_bytes + readback_bytes + 257 * 16 + 18 * 32 + 16;
    if scratch_bytes > gpu_context::MAX_GPU_TRANSIENT_BYTES {
        return Err(fail(
            "LIMIT_EXCEEDED",
            "VLFeat feature extraction exceeds the transient budget",
        ));
    }
    let mut reservation = context.reserve_transient(
        scratch_bytes,
        "VLFeat orientations and RootSIFT descriptors",
    )?;
    let mut words = Vec::with_capacity(count as usize * KEYPOINT_WORDS);
    for point in &keypoints.keypoints {
        words.extend_from_slice(&[
            point.x.to_bits(),
            point.y.to_bits(),
            point.sigma.to_bits(),
            point.response.to_bits(),
            point.octave,
            point.scale,
            point.column,
            point.row,
        ]);
    }
    let input = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("VLFeat localized keypoints"),
            contents: &words_as_le_bytes(&words),
            usage: wgpu::BufferUsages::STORAGE,
        });
    let output = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("VLFeat orientation and RootSIFT output"),
        size: output_bytes,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let debug_output = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("VLFeat selected descriptor-stage diagnostics"),
        size: debug_bytes,
        usage: wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("VLFeat feature records and optional diagnostic readback"),
        size: readback_bytes,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let exp_values = fast_exp_table_data();
    let exp_words = exp_values.iter().flatten().copied().collect::<Vec<_>>();
    let exp_table = context
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("VLFeat exponential approximation table"),
            contents: &words_as_le_bytes(&exp_words),
            usage: wgpu::BufferUsages::STORAGE,
        });
    let pipeline = pipeline(context.clone(), debug_keypoints.is_some(), parallel_debug)?;
    let mut encoder = context
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("VLFeat orientation and RootSIFT feature extraction"),
        });
    encoder.clear_buffer(&output, 0, None);
    if debug_keypoints.is_some() {
        encoder.clear_buffer(&debug_output, 0, None);
    }
    for octave in 0..scale_space.octave_count() as u32 {
        let descriptor = scale_space
            .octave(octave as usize)
            .expect("validated octave");
        for scale in 0..3u32 {
            if cancelled() {
                return Err(fail("CANCELLED", "VLFeat feature extraction cancelled"));
            }
            let gaussian = scale_space.gaussian_view(octave as usize, scale as usize + 1)?;
            let params = [
                descriptor.width,
                descriptor.height,
                count,
                octave,
                scale,
                feature_count,
                dispatch_x,
                0,
                debug_keypoints.map_or(u32::MAX, |indices| indices[0]),
                debug_keypoints.map_or(u32::MAX, |indices| indices[1]),
                0,
                0,
            ];
            let uniform = context
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("VLFeat feature stage parameters"),
                    contents: &words_as_le_bytes(&params),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
            let bind_group = context
                .device
                .create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("VLFeat feature stage bindings"),
                    layout: &pipeline.pipeline.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&gaussian),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: uniform.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: input.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: exp_table.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: output.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: debug_output.as_entire_binding(),
                        },
                    ],
                });
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("VLFeat orientation histogram and RootSIFT descriptor"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            if debug_keypoints.is_some() && !parallel_debug {
                pass.dispatch_workgroups(count.div_ceil(64), 1, 1);
            } else {
                pass.dispatch_workgroups(dispatch_x, dispatch_y, 1);
            }
        }
    }
    encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, output_staging_bytes);
    if debug_keypoints.is_some() {
        encoder.copy_buffer_to_buffer(
            &debug_output,
            0,
            &staging,
            output_staging_bytes,
            debug_bytes,
        );
    }
    let submission = context.queue.submit([encoder.finish()]);
    reservation.track_submission(&submission);
    scale_space.track_transient_submission(&submission);
    let bytes = map_bytes(&context, &staging, &submission)?;
    let mut features = Vec::new();
    for (keypoint_index, keypoint) in keypoints.keypoints.iter().enumerate() {
        for slot in 0..4usize {
            let offset = (keypoint_index * 4 + slot) * RECORD_WORDS * 4;
            if u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) == 0 {
                continue;
            }
            let angle = f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
            let mut descriptor = [0u8; 128];
            for (index, descriptor_byte) in descriptor.iter_mut().enumerate() {
                let word_offset = offset + 8 + (index / 4) * 4;
                let word =
                    u32::from_le_bytes(bytes[word_offset..word_offset + 4].try_into().unwrap());
                *descriptor_byte = ((word >> ((index % 4) * 8)) & 255) as u8;
            }
            features.push(GpuVlFeatFeature {
                keypoint: *keypoint,
                orientation: angle,
                descriptor,
            });
        }
    }
    let debug_values = if debug_keypoints.is_some() {
        bytes[output_staging_bytes as usize..]
            .chunks_exact(4)
            .map(|word| f32::from_bits(u32::from_le_bytes(word.try_into().unwrap())))
            .collect()
    } else {
        Vec::new()
    };
    drop(reservation);
    Ok((GpuVlFeatFeatureSet { context, features }, debug_values))
}

fn pipeline(
    context: Arc<GpuContext>,
    debug_capture: bool,
    parallel_debug: bool,
) -> Result<Arc<Pipeline>> {
    let cache = if debug_capture && parallel_debug {
        PARALLEL_DEBUG_PIPELINE.get_or_init(Default::default)
    } else if debug_capture {
        DEBUG_PIPELINE.get_or_init(Default::default)
    } else {
        PIPELINE.get_or_init(Default::default)
    };
    let mut installed = cache
        .lock()
        .map_err(|_| fail("GPU_SIFT_ERROR", "VLFeat feature pipeline cache poisoned"))?;
    if let Some(existing) = installed.as_ref() {
        if !Arc::ptr_eq(&existing.context, &context) {
            return Err(fail(
                "GPU_CONTEXT_MISMATCH",
                "VLFeat feature pipeline belongs to another GPU context",
            ));
        }
        return Ok(existing.clone());
    }
    let shader_source = feature_shader_source(debug_capture);
    let shader = context
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Pinned OpenMVG VLFeat orientation and RootSIFT WGSL"),
            source: wgpu::ShaderSource::Wgsl(shader_source.into()),
        });
    let layout = context
        .device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("VLFeat feature pipeline bindings"),
            entries: &[
                texture_entry(0),
                uniform_entry(1, 48),
                storage_entry(2, true),
                storage_entry(3, true),
                storage_entry(4, false),
                storage_entry(5, false),
            ],
        });
    let pipeline_layout = context
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("VLFeat feature pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
    let scope = context
        .device
        .push_error_scope(wgpu::ErrorFilter::Validation);
    let created = context
        .device
        .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Pinned OpenMVG VLFeat feature extraction"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some(if debug_capture && !parallel_debug {
                "orientation_descriptor"
            } else {
                "orientation_descriptor_parallel"
            }),
            compilation_options: Default::default(),
            cache: None,
        });
    if let Some(validation) = pollster::block_on(scope.pop()) {
        return Err(fail("GPU_SHADER_INVALID", validation));
    }
    let created = Arc::new(Pipeline {
        context,
        pipeline: created,
    });
    *installed = Some(created.clone());
    Ok(created)
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn uniform_entry(binding: u32, size: u64) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: std::num::NonZeroU64::new(size),
        },
        count: None,
    }
}

fn storage_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn map_bytes(
    context: &GpuContext,
    buffer: &wgpu::Buffer,
    submission: &wgpu::SubmissionIndex,
) -> Result<Vec<u8>> {
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
    context
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission.clone()),
            timeout: Some(std::time::Duration::from_secs(30)),
        })
        .map_err(|error| fail("GPU_READBACK_ERROR", error))?;
    receiver
        .recv_timeout(std::time::Duration::from_secs(2))
        .map_err(|error| fail("GPU_READBACK_ERROR", error))?
        .map_err(|error| fail("GPU_READBACK_ERROR", error))?;
    let mapped = buffer
        .slice(..)
        .get_mapped_range()
        .map_err(|error| fail("GPU_READBACK_ERROR", error))?;
    let bytes = mapped.to_vec();
    drop(mapped);
    buffer.unmap();
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::{
        fs,
        path::{Path, PathBuf},
        process::Command,
        time::{Instant, SystemTime, UNIX_EPOCH},
    };

    struct TempRoot {
        path: PathBuf,
        preserve: bool,
    }

    #[derive(Clone, Copy, Debug)]
    struct PinnedOrientationRecord {
        octave: u32,
        key_index: u32,
        orientation_slot: u32,
        ix: u32,
        iy: u32,
        is: u32,
        x: f32,
        y: f32,
        sigma: f32,
        angle: f64,
        rootsift_full_angle: [u8; 128],
        rootsift_serialized_f32_angle: [u8; 128],
    }

    type PinnedRawDescriptorKey = (u32, u32, u32, u32);

    struct PinnedRawDescriptor {
        bins: [f32; 128],
        rootsift: [u8; 128],
    }

    type PinnedOrientationRecords = BTreeMap<(u32, u32, u32, u32), Vec<PinnedOrientationRecord>>;
    type PinnedRawDescriptors = BTreeMap<PinnedRawDescriptorKey, PinnedRawDescriptor>;
    type PinnedDescriptorRecords = BTreeMap<(u32, u32, u32), [f32; 128]>;
    type PinnedOrientationTrace = (
        PinnedOrientationRecords,
        PinnedRawDescriptors,
        PinnedDescriptorRecords,
    );

    fn pinned_orientation_trace(
        repository: &Path,
        temp: &Path,
        decoded: &crate::gpu_media::DecodedRaster,
        gpu_angles: [f32; 2],
    ) -> PinnedOrientationTrace {
        assert_eq!(decoded.sample_bits, 8);
        assert!(matches!(decoded.channels, 1 | 3));
        let gray = if decoded.channels == 1 {
            decoded.bytes.to_vec()
        } else {
            assert_eq!(
                decoded.channel_order,
                crate::gpu_media::ChannelOrder::Native
            );
            let lut = include_bytes!("../assets/openmvg-v21-rgb-gray-corrections.bin");
            assert_eq!(&lut[..10], b"OMVGGRAY21");
            assert_eq!(lut.len(), 10 + (1 << 24) / 8);
            decoded
                .bytes
                .chunks_exact(3)
                .map(|pixel| {
                    let (red, green, blue) = (
                        u32::from(pixel[0]),
                        u32::from(pixel[1]),
                        u32::from(pixel[2]),
                    );
                    let index = (red << 16) | (green << 8) | blue;
                    let floor = (30 * red + 59 * green + 11 * blue) / 100;
                    let bit = (lut[10 + (index / 8) as usize] >> (index % 8)) & 1;
                    (floor - u32::from(bit)) as u8
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(gray.len(), decoded.width as usize * decoded.height as usize);
        let vl = repository.join(".tooling/openMVG-v2.1/src/nonFree/sift/vl");
        let archive =
            repository.join(".tooling/build-openmvg-v2.1/Darwin-arm64-Release/libvlsift.a");
        let source = repository.join("tools/camera/openmvg_vlfeat_orientation_trace_v21.cpp");
        let executable = temp.join("pinned-orientation-trace");
        let gray_path = temp.join("pinned-input-gray.u8");
        let trace_path = temp.join("pinned-orientation-trace.bin");
        let coordinate_trace_path = temp.join("pinned-coordinate-window-trace.csv");
        let raw_descriptor_path = temp.join("pinned-raw-descriptor-trace.csv");
        fs::write(&gray_path, gray).unwrap();
        let compile = Command::new("clang++")
            .arg("-std=c++17")
            .arg("-O3")
            .arg(format!("-I{}", vl.display()))
            .arg(&source)
            .arg(&archive)
            .arg("-o")
            .arg(&executable)
            .output()
            .expect("clang++ must be available for pinned orientation trace");
        assert!(
            compile.status.success(),
            "pinned orientation trace compilation failed: {}",
            String::from_utf8_lossy(&compile.stderr)
        );
        let run = Command::new(&executable)
            .arg(decoded.width.to_string())
            .arg(decoded.height.to_string())
            .arg(&gray_path)
            .arg(&trace_path)
            .arg(&coordinate_trace_path)
            .arg(&raw_descriptor_path)
            .arg(gpu_angles[0].to_string())
            .arg(gpu_angles[1].to_string())
            .output()
            .expect("run pinned full-precision orientation trace");
        assert!(
            run.status.success(),
            "pinned orientation trace failed: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        let bytes = fs::read(trace_path).unwrap();
        assert!(fs::metadata(&coordinate_trace_path).unwrap().len() > 0);
        assert!(fs::metadata(&raw_descriptor_path).unwrap().len() > 0);
        assert!(bytes.starts_with(b"VLOA22\0\0"));
        let mut cursor = 8usize;
        let read_u32 = |bytes: &[u8], cursor: &mut usize| {
            let value = u32::from_le_bytes(bytes[*cursor..*cursor + 4].try_into().unwrap());
            *cursor += 4;
            value
        };
        let count = read_u32(&bytes, &mut cursor) as usize;
        const RECORD_BYTES: usize = 44 + 128 * 2;
        assert_eq!(bytes.len(), 12 + count * RECORD_BYTES);
        let mut groups = BTreeMap::<(u32, u32, u32, u32), Vec<PinnedOrientationRecord>>::new();
        for _ in 0..count {
            let octave = read_u32(&bytes, &mut cursor);
            let key_index = read_u32(&bytes, &mut cursor);
            let orientation_slot = read_u32(&bytes, &mut cursor);
            let ix = read_u32(&bytes, &mut cursor);
            let iy = read_u32(&bytes, &mut cursor);
            let is = read_u32(&bytes, &mut cursor);
            let x = f32::from_bits(read_u32(&bytes, &mut cursor));
            let y = f32::from_bits(read_u32(&bytes, &mut cursor));
            let sigma = f32::from_bits(read_u32(&bytes, &mut cursor));
            let angle_low = u64::from(read_u32(&bytes, &mut cursor));
            let angle_high = u64::from(read_u32(&bytes, &mut cursor));
            let mut rootsift_full_angle = [0u8; 128];
            rootsift_full_angle.copy_from_slice(&bytes[cursor..cursor + 128]);
            cursor += 128;
            let mut rootsift_serialized_f32_angle = [0u8; 128];
            rootsift_serialized_f32_angle.copy_from_slice(&bytes[cursor..cursor + 128]);
            cursor += 128;
            groups
                .entry((octave, is, iy, ix))
                .or_default()
                .push(PinnedOrientationRecord {
                    octave,
                    key_index,
                    orientation_slot,
                    ix,
                    iy,
                    is,
                    x,
                    y,
                    sigma,
                    angle: f64::from_bits(angle_low | (angle_high << 32)),
                    rootsift_full_angle,
                    rootsift_serialized_f32_angle,
                });
        }
        let raw_text = fs::read_to_string(raw_descriptor_path).unwrap();
        let mut raw_descriptors = BTreeMap::new();
        let mut raw_rows = 0usize;
        for line in raw_text.lines().filter(|line| !line.starts_with('#')) {
            let fields = line.split(',').collect::<Vec<_>>();
            assert_eq!(
                fields.len(),
                260,
                "raw descriptor row has 128 bins and 128 RootSIFT bytes"
            );
            let identity = (
                fields[0].parse().unwrap(),
                fields[1].parse().unwrap(),
                fields[2].parse().unwrap(),
                fields[3].parse().unwrap(),
            );
            let mut descriptor = [0.0f32; 128];
            for (target, bits) in descriptor.iter_mut().zip(&fields[4..]) {
                *target = f32::from_bits(u32::from_str_radix(bits, 16).unwrap());
                assert!(target.is_finite());
            }
            let mut rootsift = [0u8; 128];
            for (target, byte) in rootsift.iter_mut().zip(&fields[132..]) {
                *target = byte.parse().unwrap();
            }
            assert!(raw_descriptors
                .insert(
                    identity,
                    PinnedRawDescriptor {
                        bins: descriptor,
                        rootsift
                    }
                )
                .is_none());
            raw_rows += 1;
        }
        assert_eq!(
            raw_rows, 6,
            "two stable feature IDs × three angle encodings"
        );
        let coordinate_text = fs::read_to_string(&coordinate_trace_path).unwrap();
        let mut raw_histograms = BTreeMap::<(u32, u32, u32), [f32; 128]>::new();
        let mut contribution_rows = 0usize;
        for line in coordinate_text
            .lines()
            .filter(|line| !line.starts_with('#'))
        {
            let fields = line.split(',').collect::<Vec<_>>();
            assert_eq!(
                fields.len(),
                27,
                "coordinate row includes target bin and weight"
            );
            let identity = (
                fields[0].parse::<u32>().unwrap(),
                fields[1].parse::<u32>().unwrap(),
                fields[2].parse::<u32>().unwrap(),
            );
            let target_x = fields[23].parse::<i32>().unwrap();
            let target_y = fields[24].parse::<i32>().unwrap();
            let target_t = fields[25].parse::<i32>().unwrap();
            let bin_index = (target_y + 2) * 32 + (target_x + 2) * 8 + target_t;
            assert!(
                (0..128).contains(&bin_index),
                "pinned target bin is in range"
            );
            let weight = f32::from_bits(u32::from_str_radix(fields[26], 16).unwrap());
            assert!(weight.is_finite() && weight >= 0.0);
            let histogram = raw_histograms.entry(identity).or_insert([0.0; 128]);
            histogram[bin_index as usize] += weight;
            contribution_rows += 1;
        }
        assert!(
            contribution_rows > 0,
            "pinned sample contribution trace is nonempty"
        );
        for target in [(0, 151, 0), (4, 0, 0)] {
            let histogram = raw_histograms
                .get(&target)
                .expect("stable target has pinned contribution histogram");
            assert!(histogram.iter().any(|value| *value > 0.0));
        }
        (groups, raw_descriptors, raw_histograms)
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            if !self.preserve {
                let _ = fs::remove_dir_all(&self.path);
            }
        }
    }

    #[test]
    #[ignore = "requires native GPU; probes division rounding on pinned VLFeat intermediates"]
    fn native_vlfeat_residual_division_matches_pinned_intermediate_rounding() {
        let context = gpu_context::shared().expect("native GPU context");
        // Values are from the independently instrumented pinned VLFeat run
        // for feature 180, descriptor bin 97: RAW/NORM1 and CLIP/NORM2.
        let inputs = [
            (14.519_259_f32, 1_085.633_7_f32),
            (0.013_373_995_f32, 0.539_122_2_f32),
            (3.0_f32, 255.0_f32),
            (254.0_f32, 255.0_f32),
        ];
        let mut input_words = Vec::with_capacity(inputs.len() * 2);
        for (numerator, denominator) in inputs {
            input_words.extend([numerator.to_bits(), denominator.to_bits()]);
        }
        let input = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Pinned VLFeat division operands"),
                contents: &words_as_le_bytes(&input_words),
                usage: wgpu::BufferUsages::STORAGE,
            });
        let output_bytes = (inputs.len() * 2 * 4) as u64;
        let output = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Pinned VLFeat division probe output"),
            size: output_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Pinned VLFeat division probe readback"),
            size: output_bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let source = r#"
struct Pair { numerator: u32, denominator: u32 }
@group(0) @binding(0) var<storage, read> inputs: array<Pair>;
@group(0) @binding(1) var<storage, read_write> outputs: array<vec2<u32>>;
@compute @workgroup_size(64, 1, 1)
fn probe(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= arrayLength(&inputs) { return; }
    let numerator = bitcast<f32>(inputs[gid.x].numerator);
    let denominator = bitcast<f32>(inputs[gid.x].denominator);
    let quotient = numerator / denominator;
    let residual = fma(-quotient, denominator, numerator);
    let corrected = fma(residual, 1.0 / denominator, quotient);
    outputs[gid.x] = vec2<u32>(bitcast<u32>(quotient), bitcast<u32>(corrected));
}
"#;
        let shader = context
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Pinned VLFeat residual division probe"),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
        let layout = context
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Pinned VLFeat residual division probe bindings"),
                entries: &[storage_entry(0, true), storage_entry(1, false)],
            });
        let pipeline_layout =
            context
                .device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("Pinned VLFeat residual division probe layout"),
                    bind_group_layouts: &[Some(&layout)],
                    immediate_size: 0,
                });
        let pipeline = context
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Pinned VLFeat residual division probe pipeline"),
                layout: Some(&pipeline_layout),
                module: &shader,
                entry_point: Some("probe"),
                compilation_options: Default::default(),
                cache: None,
            });
        context
            .ensure_healthy()
            .expect("division probe pipeline validation");
        let bindings = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Pinned VLFeat residual division probe group"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: input.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: output.as_entire_binding(),
                    },
                ],
            });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Pinned VLFeat residual division probe encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Pinned VLFeat residual division probe pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups((inputs.len() as u32).div_ceil(64), 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, output_bytes);
        let submission = context.queue.submit([encoder.finish()]);
        let bytes = map_bytes(&context, &staging, &submission).expect("division probe readback");
        let actual = bytes
            .chunks_exact(4)
            .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
            .collect::<Vec<_>>();
        for (index, (numerator, denominator)) in inputs.into_iter().enumerate() {
            let expected = (numerator / denominator).to_bits();
            let direct = actual[index * 2];
            let corrected = actual[index * 2 + 1];
            eprintln!(
                "division[{index}] n={numerator:?} d={denominator:?} direct={:08x} corrected={:08x} expected={expected:08x}",
                direct, corrected,
            );
            assert_eq!(corrected, expected, "residual-corrected quotient {index}");
        }
    }

    #[test]
    fn pinned_vlfeat_feature_shader_is_valid_wgsl() {
        for debug_capture in [false, true] {
            let source = feature_shader_source(debug_capture);
            let module = wgpu::naga::front::wgsl::parse_str(&source)
                .unwrap_or_else(|error| panic!("{}", error.emit_to_string(&source)));
            wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::all(),
            )
            .validate(&module)
            .expect("VLFeat feature shader variant must validate");
        }
    }

    #[test]
    #[ignore = "requires native GPU and pinned OpenMVG 2.1 VLFeat headers"]
    fn native_vlfeat_gradient_angle_binary64_promotion_matches_pinned_header() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR"));
        let include_dir = repository.join(".tooling/openMVG-v2.1/src/nonFree/sift/vl");
        let helper_source = repository.join("tools/camera/openmvg_vlfeat_angle_probe_v21.cpp");
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time should be after epoch")
            .as_nanos();
        let temp = std::env::temp_dir().join(format!(
            "afs-vlfeat-angle-promotion-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&temp).unwrap();
        let helper = temp.join("pinned-angle-probe");
        let compile = Command::new("clang++")
            .arg("-std=c++17")
            .arg("-O2")
            .arg(format!("-I{}", include_dir.display()))
            .arg(&helper_source)
            .arg("-o")
            .arg(&helper)
            .output()
            .expect("clang++ must compile the pinned angle probe");
        assert!(
            compile.status.success(),
            "pinned angle probe compilation failed: {}",
            String::from_utf8_lossy(&compile.stderr)
        );
        let oracle = Command::new(&helper)
            .output()
            .expect("run the pinned angle probe");
        assert!(oracle.status.success());
        let oracle_rows = String::from_utf8(oracle.stdout)
            .expect("angle probe output is UTF-8")
            .lines()
            .map(|line| {
                let words = line
                    .split_whitespace()
                    .map(|word| u32::from_str_radix(word, 16).unwrap())
                    .collect::<Vec<_>>();
                assert_eq!(words.len(), 3);
                [words[0], words[1], words[2]]
            })
            .collect::<Vec<_>>();
        assert_eq!(oracle_rows.len(), 10);

        let cases = [
            [0.061_256_41_f32, -0.683_324_8_f32],
            [1.0, 0.0],
            [-1.0, 0.0],
            [0.0, -1.0],
            [2.0f32.powi(-20), -1.0],
            [-2.0f32.powi(-20), -1.0],
            [2.0f32.powi(-20), 1.0],
            [-2.0f32.powi(-20), 1.0],
            [1.0, -2.0f32.powi(-20)],
            [-1.0, -2.0f32.powi(-20)],
        ];
        let input_words = cases
            .iter()
            .flat_map(|case| [case[0].to_bits(), case[1].to_bits()])
            .collect::<Vec<_>>();
        let input_bytes = words_as_le_bytes(&input_words);
        let output_bytes = (cases.len() * 16) as u64;
        let context = gpu_context::shared().expect("native GPU context");
        let mut reservation = context
            .reserve_transient(
                input_bytes.len() as u64 + output_bytes * 2,
                "VLFeat gradient-angle promotion oracle",
            )
            .unwrap();
        let input = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Pinned gradient angle operands"),
                contents: &input_bytes,
                usage: wgpu::BufferUsages::STORAGE,
            });
        let output = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Promoted gradient angle output"),
            size: output_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Promoted gradient angle readback"),
            size: output_bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let pair_start = FEATURES_WGSL.find("// Binary64 emulation").unwrap();
        let exp_start = FEATURES_WGSL.find("fn fast_expn_binary64").unwrap();
        let angle_start = FEATURES_WGSL.find("fn fast_atan2").unwrap();
        let gradient_start = FEATURES_WGSL.find("fn gradient_components").unwrap();
        let arithmetic = format!(
            "{}\n{}",
            &FEATURES_WGSL[pair_start..exp_start],
            &FEATURES_WGSL[angle_start..gradient_start]
        );
        let shader_source = format!(
            r#"
const PI: f32 = 3.14159265358979323846;
const TWO_PI: f32 = 6.28318530717958647692;
const EPSILON_F: f32 = 1.19209290e-7;
@group(0) @binding(0) var<storage, read> samples: array<vec2<f32>>;
@group(0) @binding(1) var<storage, read_write> outputs: array<vec4<u32>>;
{arithmetic}
@compute @workgroup_size(64, 1, 1)
fn probe(@builtin(global_invocation_id) gid: vec3<u32>) {{
    if gid.x >= arrayLength(&samples) {{ return; }}
    let gy = samples[gid.x].x;
    let gx = samples[gid.x].y;
    let raw = fast_atan2(gy, gx);
    let abs_raw = pair_from_f32(abs(raw));
    let two_pi = U64Pair(0x54442d18u, 0x401921fbu);
    var promoted = two_pi;
    if raw < 0.0 {{
        promoted = pair_subtract_positive(two_pi, abs_raw);
    }} else {{
        promoted = pair_add_positive(abs_raw, two_pi);
    }}
    let pinned = mod_2pi(pair_to_f32(promoted));
    let direct = mod_2pi(raw + TWO_PI);
    outputs[gid.x] = vec4<u32>(bitcast<u32>(raw), bitcast<u32>(pinned), bitcast<u32>(direct), 0u);
}}
"#
        );
        let module = context
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("VLFeat promoted gradient angle probe"),
                source: wgpu::ShaderSource::Wgsl(shader_source.clone().into()),
            });
        let pipeline = context
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("VLFeat promoted gradient angle probe"),
                layout: None,
                module: &module,
                entry_point: Some("probe"),
                compilation_options: Default::default(),
                cache: None,
            });
        let bindings = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("VLFeat promoted gradient angle probe bindings"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: input.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: output.as_entire_binding(),
                    },
                ],
            });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("VLFeat promoted gradient angle encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("VLFeat promoted gradient angle dispatch"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups(cases.len().div_ceil(64) as u32, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, output_bytes);
        let submission = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&submission);
        context
            .device
            .poll(wgpu::PollType::Poll)
            .expect("GPU gradient angle submission poll");
        context
            .ensure_healthy()
            .expect("GPU gradient angle submission validation");
        let bytes = map_bytes(&context, &staging, &submission).unwrap();
        let actual = bytes
            .chunks_exact(16)
            .map(|record| {
                std::array::from_fn::<_, 4, _>(|index| {
                    u32::from_le_bytes(record[index * 4..index * 4 + 4].try_into().unwrap())
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(actual.len(), oracle_rows.len());
        for (index, (gpu, pinned)) in actual.iter().zip(&oracle_rows).enumerate() {
            assert_eq!(gpu[0], pinned[0], "raw fast atan differs for case {index}");
            assert_eq!(
                gpu[1], pinned[1],
                "binary64 promotion differs for case {index}"
            );
            assert_eq!(
                gpu[2], pinned[2],
                "f32 constant control differs for case {index}"
            );
        }
        assert_ne!(oracle_rows[0][1], oracle_rows[0][2]);
        let _ = fs::remove_dir_all(temp);
    }

    #[test]
    #[ignore = "requires native GPU and pinned OpenMVG 2.1 ComputeFeatures -m SIFT"]
    fn native_vlfeat_orientation_and_rootsift_match_compute_features() {
        let repository = Path::new(env!("CARGO_MANIFEST_DIR"));
        let runtime = repository.join(".tooling/openmvg-runtime-v2.1/bin");
        let image_listing = runtime.join("openMVG_main_SfMInit_ImageListing");
        let compute_features_bin = runtime.join("openMVG_main_ComputeFeatures");
        let sensor_db = repository
            .join(".tooling/openmvg-runtime-v2.1/share/openMVG/sensor_width_camera_database.txt");
        let source = repository.join("examples/roto/astronaut.png");
        assert!(image_listing.is_file() && compute_features_bin.is_file() && sensor_db.is_file());
        assert!(source.is_file());
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time should be after epoch")
            .as_nanos();
        let preserve = std::env::var_os("AFS_KEEP_VLFEAT_ORACLE").is_some_and(|value| value == "1");
        let temp_path = if preserve {
            repository
                .join("out/perf-audit-2026-10-07/vlfeat-descriptor-provenance")
                .join(format!("run-{}-{unique}", std::process::id()))
        } else {
            std::env::temp_dir().join(format!(
                "afs-vlfeat-descriptor-oracle-{}-{unique}",
                std::process::id()
            ))
        };
        let temp = TempRoot {
            path: temp_path,
            preserve,
        };
        fs::create_dir_all(&temp.path).unwrap();
        let images = temp.path.join("images");
        let matches = temp.path.join("matches");
        fs::create_dir_all(&images).unwrap();
        fs::create_dir_all(&matches).unwrap();
        let copied_source = images.join("frame.png");
        fs::copy(&source, &copied_source).unwrap();
        let cwd = std::env::current_dir().expect("test working directory");
        let captured_environment = [
            "OMP_NUM_THREADS",
            "OMP_DYNAMIC",
            "OMP_PROC_BIND",
            "VECLIB_MAXIMUM_THREADS",
            "LC_ALL",
            "LANG",
            "TMPDIR",
            "DYLD_LIBRARY_PATH",
            "DYLD_FRAMEWORK_PATH",
            "DYLD_FALLBACK_LIBRARY_PATH",
            "OPENMVG_NUM_THREADS",
        ]
        .into_iter()
        .filter_map(|name| {
            std::env::var_os(name).map(|value| (name, value.to_string_lossy().into_owned()))
        })
        .collect::<std::collections::BTreeMap<_, _>>();
        let mut command_records = Vec::new();
        let mut run = |binary: &Path, args: &[&std::ffi::OsStr]| {
            let result = Command::new(binary)
                .args(args)
                .env("OMP_NUM_THREADS", "1")
                .current_dir(&cwd)
                .output()
                .unwrap_or_else(|error| panic!("failed to run {}: {error}", binary.display()));
            command_records.push(serde_json::json!({
                "binary": binary,
                "arguments": args.iter().map(|arg| arg.to_string_lossy().into_owned()).collect::<Vec<_>>(),
                "cwd": cwd,
                "environment_overrides": {"OMP_NUM_THREADS": "1"},
                "inherits_parent_environment": true,
                "exit_code": result.status.code(),
                "stdout": String::from_utf8_lossy(&result.stdout),
                "stderr": String::from_utf8_lossy(&result.stderr),
                "stdout_sha256": crate::particle_bake::hex(&crate::particle_bake::sha256(&result.stdout)),
                "stderr_sha256": crate::particle_bake::hex(&crate::particle_bake::sha256(&result.stderr)),
            }));
            if preserve {
                let checkpoint = serde_json::json!({
                    "status": "running",
                    "commands": command_records,
                });
                fs::write(
                    temp.path.join("provenance.json"),
                    serde_json::to_vec_pretty(&checkpoint).unwrap(),
                )
                .unwrap();
            }
            assert!(
                result.status.success(),
                "{} failed:\n{}\n{}",
                binary.display(),
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            );
        };
        run(
            &image_listing,
            &[
                "-i".as_ref(),
                images.as_os_str(),
                "-o".as_ref(),
                matches.as_os_str(),
                "-d".as_ref(),
                sensor_db.as_os_str(),
                "-f".as_ref(),
                "1000".as_ref(),
                "-c".as_ref(),
                "1".as_ref(),
            ],
        );
        run(
            &compute_features_bin,
            &[
                "-i".as_ref(),
                matches.join("sfm_data.json").as_os_str(),
                "-o".as_ref(),
                matches.as_os_str(),
                "-m".as_ref(),
                "SIFT".as_ref(),
                "-p".as_ref(),
                "NORMAL".as_ref(),
                "-f".as_ref(),
                "1".as_ref(),
            ],
        );
        let expected_features = fs::read_to_string(matches.join("frame.feat"))
            .unwrap()
            .lines()
            .map(|line| {
                let values = line
                    .split_whitespace()
                    .map(|value| value.parse::<f32>().expect("numeric SIFT feature"))
                    .collect::<Vec<_>>();
                assert_eq!(values.len(), 4);
                [values[0], values[1], values[2], values[3]]
            })
            .collect::<Vec<_>>();
        let payload = fs::read(matches.join("frame.desc")).unwrap();
        assert!(payload.len() >= 8);
        let expected_count = u64::from_le_bytes(payload[0..8].try_into().unwrap()) as usize;
        assert_eq!(payload.len(), 8 + expected_count * 128);
        assert_eq!(expected_features.len(), expected_count);
        let expected_descriptors = &payload[8..];

        let decoded = crate::media::decode_gpu_source(&source).unwrap();
        let scale_space = crate::gpu_sift::build_vlfeat_scale_space(&decoded, &|| false).unwrap();
        let mut localized = crate::gpu_vl_sift::detect_localize(
            &scale_space,
            crate::gpu_vl_sift::VlFeatParams::default(),
            &|| false,
        )
        .unwrap();
        // Capture production-only descriptor timings after decode, scale-space,
        // and localization have completed. The first call includes any lazy
        // pipeline setup; subsequent calls are warm. Each call includes the
        // production GPU submission and feature readback. Debug capture and
        // the pinned CPU oracle are deliberately outside these timings.
        let production_started = Instant::now();
        let actual = compute_features(&scale_space, &localized, &|| false).unwrap();
        let production_cold_ms = production_started.elapsed().as_secs_f64() * 1000.0;
        let mut production_warm_ms = Vec::with_capacity(2);
        for _ in 0..2 {
            let started = Instant::now();
            let warm = compute_features(&scale_space, &localized, &|| false).unwrap();
            production_warm_ms.push(started.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(warm.features.len(), actual.features.len());
            assert!(warm
                .features
                .iter()
                .zip(&actual.features)
                .all(|(left, right)| left.descriptor == right.descriptor));
        }
        let (pinned_orientations, pinned_raw_descriptors, pinned_raw_histograms) = if preserve {
            assert!(actual.features.len() > 545);
            pinned_orientation_trace(
                repository,
                &temp.path,
                &decoded,
                [
                    actual.features[180].orientation,
                    actual.features[545].orientation,
                ],
            )
        } else {
            (BTreeMap::new(), BTreeMap::new(), BTreeMap::new())
        };
        if preserve {
            let coordinate_csv =
                fs::read_to_string(temp.path.join("pinned-coordinate-window-trace.csv"))
                    .expect("retained pinned coordinate/window trace is readable");
            assert!(coordinate_csv
                .lines()
                .any(|line| line.starts_with("0,151,0,")));
            assert!(coordinate_csv
                .lines()
                .any(|line| line.starts_with("4,0,0,")));
        }
        let mut production_timing = serde_json::json!({
            "scope": "production compute_features only; decode, scale-space and localization excluded; includes submit/readback",
            "cold_ms": production_cold_ms,
            "warm_ms": production_warm_ms,
            "keypoints": localized.keypoints.len(),
            "debug_capture_enabled": false,
        });
        let common = expected_features.len().min(actual.features.len());
        let mut max_geometry_error = [0.0f32; 4];
        let mut geometry_mismatches = 0usize;
        let mut descriptor_mismatches = 0usize;
        let mut descriptor_max_delta = 0u8;
        let mut descriptor_delta_sum = 0u64;
        let mut first_descriptor_difference = None;
        let mut descriptor_differences = Vec::new();
        for index in 0..common {
            let reference = expected_features[index];
            let feature = &actual.features[index];
            let angle_delta = (feature.orientation - reference[3]).abs();
            let angle_delta = angle_delta.min((std::f32::consts::TAU - angle_delta).abs());
            let errors = [
                (feature.keypoint.x - reference[0]).abs(),
                (feature.keypoint.y - reference[1]).abs(),
                (feature.keypoint.sigma - reference[2]).abs(),
                angle_delta,
            ];
            for axis in 0..4 {
                max_geometry_error[axis] = max_geometry_error[axis].max(errors[axis]);
            }
            if errors.iter().any(|error| *error > 0.02) {
                geometry_mismatches += 1;
            }
            for byte_index in 0..128 {
                let expected = expected_descriptors[index * 128 + byte_index];
                let actual = feature.descriptor[byte_index];
                let delta = expected.abs_diff(actual);
                if delta != 0 {
                    descriptor_mismatches += 1;
                    descriptor_delta_sum += u64::from(delta);
                    descriptor_max_delta = descriptor_max_delta.max(delta);
                    first_descriptor_difference
                        .get_or_insert((index, byte_index, expected, actual));
                    descriptor_differences.push(serde_json::json!({
                        "feature": index,
                        "byte": byte_index,
                        "expected": expected,
                        "actual": actual,
                        "delta": delta,
                    }));
                }
            }
        }
        production_timing["parity_status"] = serde_json::json!(if descriptor_mismatches == 0 {
            "pass"
        } else {
            "fail"
        });
        production_timing["descriptor_bytes_compared"] = serde_json::json!(common * 128);
        production_timing["descriptor_byte_mismatches"] = serde_json::json!(descriptor_mismatches);
        production_timing["descriptor_max_delta"] = serde_json::json!(descriptor_max_delta);
        production_timing["first_descriptor_difference"] =
            serde_json::json!(first_descriptor_difference);
        fs::write(
            temp.path.join("production-descriptor-timing.json"),
            serde_json::to_vec_pretty(&production_timing).unwrap(),
        )
        .unwrap();
        if preserve {
            // Separate descriptor arithmetic from localizer coordinate
            // deltas using pinned stable keypoint identities. A C++ sidecar
            // also records the full double orientation before `.feat` casts
            // it to f32; no CPU angle is fed into GPU production math.
            let original_keypoints = localized.keypoints.clone();
            let mut expected_groups = Vec::<(usize, usize)>::new();
            for (index, feature) in expected_features.iter().enumerate() {
                if let Some((_, end)) = expected_groups.last_mut() {
                    let prior = expected_features[*end - 1];
                    if prior[..3] == feature[..3] {
                        *end += 1;
                        continue;
                    }
                }
                expected_groups.push((index, index + 1));
            }
            let mut reference_keypoints = original_keypoints.clone();
            let mut missing_stable_identities = Vec::new();
            for point in &mut reference_keypoints {
                let identity = (point.octave, point.scale, point.row, point.column);
                if let Some(record) = pinned_orientations
                    .get(&identity)
                    .and_then(|records| records.first())
                {
                    point.x = record.x;
                    point.y = record.y;
                    point.sigma = record.sigma;
                } else {
                    missing_stable_identities.push(identity);
                }
            }
            localized.keypoints = reference_keypoints;
            let reference_input = compute_features(&scale_space, &localized, &|| false)
                .expect("descriptor run using pinned CPU feature coordinates");
            let reference_common = expected_features.len().min(reference_input.features.len());
            let mut reference_descriptor_mismatches = 0usize;
            let mut reference_first_difference = None;
            for feature_index in 0..reference_common {
                for byte_index in 0..128usize {
                    let expected = expected_descriptors[feature_index * 128 + byte_index];
                    let actual = reference_input.features[feature_index].descriptor[byte_index];
                    if expected != actual {
                        reference_descriptor_mismatches += 1;
                        reference_first_difference.get_or_insert((
                            feature_index,
                            byte_index,
                            expected,
                            actual,
                        ));
                    }
                }
            }
            let mut orientation_slots = BTreeMap::<(u32, u32, u32, u32), usize>::new();
            let mut full_angle_trace = Vec::new();
            let mut missing_orientation_records = Vec::new();
            let mut pinned_full_angle_vs_file_mismatches = 0usize;
            let mut pinned_f32_angle_vs_file_mismatches = 0usize;
            let mut gpu_vs_f32_angle_mismatches = 0usize;
            for (feature_index, feature) in actual.features.iter().enumerate() {
                let identity = (
                    feature.keypoint.octave,
                    feature.keypoint.scale,
                    feature.keypoint.row,
                    feature.keypoint.column,
                );
                let slot = orientation_slots.entry(identity).or_default();
                if let Some(record) = pinned_orientations
                    .get(&identity)
                    .and_then(|records| records.get(*slot))
                {
                    for byte_index in 0..128usize {
                        let expected = expected_descriptors[feature_index * 128 + byte_index];
                        if record.rootsift_full_angle[byte_index] != expected {
                            pinned_full_angle_vs_file_mismatches += 1;
                        }
                        if record.rootsift_serialized_f32_angle[byte_index] != expected {
                            pinned_f32_angle_vs_file_mismatches += 1;
                        }
                        if feature.descriptor[byte_index]
                            != record.rootsift_serialized_f32_angle[byte_index]
                        {
                            gpu_vs_f32_angle_mismatches += 1;
                        }
                    }
                    let descriptor_mismatches = feature
                        .descriptor
                        .iter()
                        .zip(&expected_descriptors[feature_index * 128..(feature_index + 1) * 128])
                        .filter(|(gpu, cpu)| *gpu != *cpu)
                        .count();
                    full_angle_trace.push(serde_json::json!({
                        "feature_index": feature_index,
                        "identity": identity,
                        "pinned_key_index": record.key_index,
                        "pinned_orientation_slot": record.orientation_slot,
                        "pinned_index": [record.octave, record.is, record.iy, record.ix],
                        "pinned_f64_angle_bits": record.angle.to_bits(),
                        "pinned_f64_angle": record.angle,
                        "pinned_serialized_f32_angle": record.angle as f32,
                        "pinned_full_angle_descriptor_mismatches": record.rootsift_full_angle.iter()
                            .zip(&expected_descriptors[feature_index * 128..(feature_index + 1) * 128])
                            .filter(|(actual, expected)| actual != expected)
                            .count(),
                        "pinned_serialized_f32_angle_descriptor_mismatches": record.rootsift_serialized_f32_angle.iter()
                            .zip(&expected_descriptors[feature_index * 128..(feature_index + 1) * 128])
                            .filter(|(actual, expected)| actual != expected)
                            .count(),
                        "gpu_vs_pinned_serialized_f32_angle_descriptor_mismatches": feature.descriptor.iter()
                            .zip(record.rootsift_serialized_f32_angle.iter())
                            .filter(|(actual, rounded)| actual != rounded)
                            .count(),
                        "gpu_f32_angle": feature.orientation,
                        "gpu_f32_angle_bits": feature.orientation.to_bits(),
                        "angle_delta": (record.angle - f64::from(feature.orientation)).abs(),
                        "pinned_xy_sigma": [record.x, record.y, record.sigma],
                        "gpu_xy_sigma": [feature.keypoint.x, feature.keypoint.y, feature.keypoint.sigma],
                        "descriptor_byte_mismatches": descriptor_mismatches,
                    }));
                } else {
                    missing_orientation_records.push(serde_json::json!({
                        "feature_index": feature_index,
                        "identity": identity,
                        "orientation_slot": *slot,
                    }));
                }
                *slot += 1;
            }
            fs::write(
                temp.path
                    .join("pinned-coordinate-descriptor-diagnostic.json"),
                serde_json::to_vec_pretty(&serde_json::json!({
                    "expected_feature_count": expected_features.len(),
                    "gpu_feature_count": reference_input.features.len(),
                    "expected_orientation_group_count": expected_groups.len(),
                    "pinned_stable_identity_group_count": pinned_orientations.len(),
                    "localized_keypoint_count": original_keypoints.len(),
                    "missing_stable_identities": missing_stable_identities,
                    "missing_orientation_records": missing_orientation_records,
                    "pinned_full_angle_vs_file_mismatches": pinned_full_angle_vs_file_mismatches,
                    "pinned_serialized_f32_angle_vs_file_mismatches": pinned_f32_angle_vs_file_mismatches,
                    "gpu_vs_pinned_serialized_f32_angle_mismatches": gpu_vs_f32_angle_mismatches,
                    "descriptor_bytes_compared": reference_common * 128,
                    "descriptor_mismatches": reference_descriptor_mismatches,
                    "first_descriptor_difference": reference_first_difference,
                    "full_angle_trace": full_angle_trace,
                }))
                .unwrap(),
            )
            .unwrap();
            localized.keypoints = original_keypoints;

            let target_features = [180usize, 545usize];
            let debug_keypoint_indices = target_features.map(|feature_index| {
                let target = actual
                    .features
                    .get(feature_index)
                    .expect("diagnostic feature index is present")
                    .keypoint;
                localized
                    .keypoints
                    .iter()
                    .position(|point| *point == target)
                    .expect("diagnostic feature keypoint is present") as u32
            });
            assert_ne!(debug_keypoint_indices[0], debug_keypoint_indices[1]);
            let (debugged, debug_values) = compute_features_with_debug(
                &scale_space,
                &localized,
                &|| false,
                debug_keypoint_indices,
            )
            .unwrap();
            assert_eq!(debugged.features.len(), actual.features.len());
            let (parallel_debugged, parallel_debug_values) = compute_features_with_parallel_debug(
                &scale_space,
                &localized,
                &|| false,
                debug_keypoint_indices,
            )
            .unwrap();
            assert_eq!(parallel_debugged.features.len(), actual.features.len());
            let read_debug_word = |values: &[f32], word: usize| values[word].to_bits();
            let mut cooperative_stage_records = Vec::new();
            for (target_number, feature_index) in target_features.iter().enumerate() {
                let feature = &actual.features[*feature_index];
                let pin_group_key = (
                    feature.keypoint.octave,
                    feature.keypoint.scale,
                    feature.keypoint.row,
                    feature.keypoint.column,
                );
                let pinned_identity = pinned_orientations
                    .get(&pin_group_key)
                    .expect("stable pinned octave/scale/row/column identity is present")
                    .iter()
                    .map(|record| {
                        serde_json::json!({
                            "octave": record.octave,
                            "key_index": record.key_index,
                            "orientation_slot": record.orientation_slot,
                            "ix": record.ix,
                            "iy": record.iy,
                            "is": record.is,
                            "x": record.x,
                            "y": record.y,
                            "sigma": record.sigma,
                            "angle_f64": record.angle,
                        })
                    })
                    .collect::<Vec<_>>();
                let expected_identity = match *feature_index {
                    180 => (0, 151, 0, 1, 41, 194),
                    545 => (4, 0, 0, 0, 22, 2),
                    _ => unreachable!("only the two fixed diagnostic targets are recorded"),
                };
                assert!(pinned_identity.iter().any(|record| {
                    record["octave"] == expected_identity.0
                        && record["key_index"] == expected_identity.1
                        && record["orientation_slot"] == expected_identity.2
                        && record["is"] == expected_identity.3
                        && record["ix"] == expected_identity.4
                        && record["iy"] == expected_identity.5
                }));
                let orientation_slot = actual.features[..*feature_index]
                    .iter()
                    .filter(|candidate| candidate.keypoint == feature.keypoint)
                    .count();
                let debug_slot = target_number * 4 + orientation_slot;
                let base = debug_slot * DEBUG_WORDS_PER_ORIENTATION;
                let stage = |values: &[f32], offset: usize| {
                    values[base + offset..base + offset + 128]
                        .iter()
                        .map(|value| f64::from(*value))
                        .collect::<Vec<_>>()
                };
                let serial_raw = stage(&debug_values, 0);
                let parallel_raw = stage(&parallel_debug_values, 0);
                let serial_first_l2 = stage(&debug_values, 128);
                let parallel_first_l2 = stage(&parallel_debug_values, 128);
                let serial_after_clip = stage(&debug_values, 256);
                let parallel_after_clip = stage(&parallel_debug_values, 256);
                let serial_second_l2 = stage(&debug_values, 384);
                let parallel_second_l2 = stage(&parallel_debug_values, 384);
                let expected_identity = match *feature_index {
                    180 => (0, 151, 0, 1, 41, 194),
                    545 => (4, 0, 0, 0, 22, 2),
                    _ => unreachable!("only the two fixed diagnostic targets are recorded"),
                };
                let pinned_raw = pinned_raw_descriptors
                    .get(&(
                        expected_identity.0,
                        expected_identity.1,
                        expected_identity.2,
                        1,
                    ))
                    .expect("pinned serialized-angle raw descriptor has a stable-ID row");
                let pinned_gpu_angle_raw = pinned_raw_descriptors
                    .get(&(
                        expected_identity.0,
                        expected_identity.1,
                        expected_identity.2,
                        2,
                    ))
                    .expect("pinned GPU-angle raw descriptor has a stable-ID row");
                let pinned_histogram = pinned_raw_histograms
                    .get(&(
                        expected_identity.0,
                        expected_identity.1,
                        expected_identity.2,
                    ))
                    .expect("pinned contribution trace has a stable-ID raw histogram");
                assert!(pinned_histogram.iter().any(|value| *value > 0.0));
                let raw_histogram_deltas = parallel_raw
                    .iter()
                    .zip(pinned_histogram)
                    .map(|(gpu, cpu)| (gpu - f64::from(*cpu)).abs())
                    .collect::<Vec<_>>();
                let raw_histogram_mismatches = parallel_raw
                    .iter()
                    .zip(pinned_histogram)
                    .filter(|(gpu, cpu)| **gpu != f64::from(**cpu))
                    .count();
                let pinned_raw_deltas = parallel_second_l2
                    .iter()
                    .zip(&pinned_raw.bins)
                    .map(|(gpu, cpu)| (gpu - f64::from(*cpu)).abs())
                    .collect::<Vec<_>>();
                let pinned_raw_mismatches = parallel_second_l2
                    .iter()
                    .zip(&pinned_raw.bins)
                    .filter(|(gpu, cpu)| **gpu != f64::from(**cpu))
                    .count();
                let gpu_angle_raw_deltas = parallel_second_l2
                    .iter()
                    .zip(&pinned_gpu_angle_raw.bins)
                    .map(|(gpu, cpu)| (gpu - f64::from(*cpu)).abs())
                    .collect::<Vec<_>>();
                let gpu_angle_raw_mismatches = parallel_second_l2
                    .iter()
                    .zip(&pinned_gpu_angle_raw.bins)
                    .filter(|(gpu, cpu)| **gpu != f64::from(**cpu))
                    .count();
                let gpu_angle_final_mismatches = actual.features[*feature_index]
                    .descriptor
                    .iter()
                    .zip(&pinned_gpu_angle_raw.rootsift)
                    .filter(|(gpu, cpu)| *gpu != *cpu)
                    .count();
                assert!(serial_raw.iter().any(|value| *value != 0.0));
                assert!(parallel_raw.iter().any(|value| *value != 0.0));
                let serial_sample_count =
                    read_debug_word(&debug_values, base + DEBUG_STAGE_WORDS) as usize;
                assert!(
                    serial_sample_count > 0,
                    "serial target-bin sample trace is nonempty"
                );
                let samples_start = base + DEBUG_STAGE_WORDS + DEBUG_SAMPLE_HEADER_WORDS;
                let sample_count =
                    read_debug_word(&parallel_debug_values, base + DEBUG_STAGE_WORDS) as usize;
                assert!(
                    sample_count <= DEBUG_SAMPLE_CAP,
                    "cooperative descriptor target-bin trace exceeded bounded capture capacity"
                );
                assert!(
                    sample_count > 0,
                    "cooperative target-bin sample trace is nonempty"
                );
                let mut parallel_target_samples = Vec::new();
                for sample_index in 0..sample_count {
                    let sample = samples_start + sample_index * DEBUG_SAMPLE_WORDS;
                    let weight_bits = read_debug_word(&parallel_debug_values, sample + 22);
                    if weight_bits == 0 {
                        continue;
                    }
                    let word_f32 = |offset: usize| {
                        f64::from(f32::from_bits(read_debug_word(
                            &parallel_debug_values,
                            sample + offset,
                        )))
                    };
                    parallel_target_samples.push(serde_json::json!({
                        "sample_index": sample_index,
                        "dx": read_debug_word(&parallel_debug_values, sample) as i32,
                        "dy": read_debug_word(&parallel_debug_values, sample + 1) as i32,
                        "gx": word_f32(2), "gy": word_f32(3), "magnitude": word_f32(8),
                        "angle": word_f32(13), "theta": word_f32(14),
                        "nx": word_f32(15), "ny": word_f32(16), "nt": word_f32(17),
                        "window": word_f32(18), "fraction_x": word_f32(19),
                        "fraction_y": word_f32(20), "fraction_t": word_f32(21),
                        "weight": f64::from(f32::from_bits(weight_bits)),
                    }));
                }
                let max_abs_delta = |left: &[f64], right: &[f64]| {
                    left.iter()
                        .zip(right)
                        .map(|(a, b)| (a - b).abs())
                        .fold(0.0f64, f64::max)
                };
                cooperative_stage_records.push(serde_json::json!({
                    "feature_index": feature_index,
                    "keypoint_index": debug_keypoint_indices[target_number],
                    "pinned_stable_identity": pinned_identity,
                    "orientation_slot": orientation_slot,
                    "gpu_orientation_f32": feature.orientation,
                    "serial_descriptor_matches_pinned": debugged.features[*feature_index]
                        .descriptor.as_slice()
                        == &expected_descriptors[*feature_index * 128..(*feature_index + 1) * 128],
                    "parallel_debug_descriptor_matches_production": parallel_debugged.features[*feature_index].descriptor
                        == actual.features[*feature_index].descriptor,
                    "raw_histogram_max_abs_delta": max_abs_delta(&serial_raw, &parallel_raw),
                    "first_l2_max_abs_delta": max_abs_delta(&serial_first_l2, &parallel_first_l2),
                    "clipped_histogram_max_abs_delta": max_abs_delta(&serial_after_clip, &parallel_after_clip),
                    "second_l2_max_abs_delta": max_abs_delta(&serial_second_l2, &parallel_second_l2),
                    "serial_sum": f64::from(debug_values[base + 768]),
                    "parallel_sum": f64::from(parallel_debug_values[base + 768]),
                    "serial_raw_histogram": serial_raw,
                    "parallel_raw_histogram": parallel_raw,
                    "serial_first_l2": serial_first_l2,
                    "parallel_first_l2": parallel_first_l2,
                    "serial_after_clip": serial_after_clip,
                    "parallel_after_clip": parallel_after_clip,
                    "serial_second_l2": serial_second_l2,
                    "parallel_second_l2": parallel_second_l2,
                    "pinned_contribution_raw_histogram": pinned_histogram.as_slice(),
                    "parallel_raw_vs_pinned_contribution_max_abs_delta": raw_histogram_deltas
                        .iter()
                        .copied()
                        .fold(0.0f64, f64::max),
                    "parallel_raw_vs_pinned_contribution_mismatches": raw_histogram_mismatches,
                    "pinned_raw_descriptor_serialized_angle": pinned_raw.bins.as_slice(),
                    "parallel_second_l2_vs_pinned_raw_max_abs_delta": pinned_raw_deltas
                        .iter()
                        .copied()
                        .fold(0.0f64, f64::max),
                    "parallel_second_l2_vs_pinned_raw_mismatches": pinned_raw_mismatches,
                    "pinned_raw_descriptor_gpu_angle": pinned_gpu_angle_raw.bins.as_slice(),
                    "parallel_second_l2_vs_pinned_gpu_angle_max_abs_delta": gpu_angle_raw_deltas
                        .iter()
                        .copied()
                        .fold(0.0f64, f64::max),
                    "parallel_second_l2_vs_pinned_gpu_angle_mismatches": gpu_angle_raw_mismatches,
                    "pinned_gpu_angle_rootsift_bytes": pinned_gpu_angle_raw.rootsift.as_slice(),
                    "gpu_output_vs_pinned_gpu_angle_rootsift_mismatches": gpu_angle_final_mismatches,
                    "parallel_target_samples": parallel_target_samples,
                }));
            }
            fs::write(
                temp.path
                    .join("cooperative-descriptor-stage-diagnostic.json"),
                serde_json::to_vec_pretty(&serde_json::json!({
                    "diagnostic_only": true,
                    "parallel_debug_shader_may_change_codegen": true,
                    "production_parity_is_still_checked_separately": true,
                    "records": cooperative_stage_records,
                }))
                .unwrap(),
            )
            .unwrap();
            let mut variant_differences = Vec::new();
            let mut variant_mismatch_count = 0usize;
            for (feature_index, (left, right)) in
                debugged.features.iter().zip(&actual.features).enumerate()
            {
                for (byte_index, (debug_byte, production_byte)) in
                    left.descriptor.iter().zip(&right.descriptor).enumerate()
                {
                    if debug_byte != production_byte {
                        variant_mismatch_count += 1;
                        if variant_differences.len() < 16 {
                            variant_differences.push(serde_json::json!({
                                "feature": feature_index,
                                "byte": byte_index,
                                "debug": debug_byte,
                                "production": production_byte,
                            }));
                        }
                    }
                }
            }
            // Debug instrumentation changes Metal code generation enough to
            // move values across a byte-quantization boundary. Record this
            // diagnostic separately; production parity is asserted below
            // against the pinned OpenMVG output, not against an instrumented
            // shader variant.
            fs::write(
                temp.path.join("debug-vs-production-descriptor-diff.json"),
                serde_json::to_vec_pretty(&serde_json::json!({
                    "mismatching_bytes": variant_mismatch_count,
                    "first_differences": variant_differences,
                }))
                .unwrap(),
            )
            .unwrap();
            let debug_records = target_features
                .iter()
                .enumerate()
                .map(|(target_number, feature_index)| {
                    let feature = &actual.features[*feature_index];
                    let orientation_slot = actual.features[..*feature_index]
                        .iter()
                        .filter(|candidate| candidate.keypoint == feature.keypoint)
                        .count();
                    let record_index = target_number * 4 + orientation_slot;
                    let base = record_index * DEBUG_WORDS_PER_ORIENTATION;
                    let stage = |stage_index: usize| {
                        debug_values[base + stage_index * 128..base + (stage_index + 1) * 128]
                            .to_vec()
                    };
                    let sample_count = debug_values[base + DEBUG_STAGE_WORDS].to_bits() as usize;
                    let sample_overflow = debug_values[base + DEBUG_STAGE_WORDS + 1].to_bits();
                    let samples = (0..sample_count)
                        .map(|sample_index| {
                            let sample_base = base
                                + DEBUG_STAGE_WORDS
                                + DEBUG_SAMPLE_HEADER_WORDS
                                + sample_index * DEBUG_SAMPLE_WORDS;
                            serde_json::json!({
                                "dx": debug_values[sample_base].to_bits() as i32,
                                "dy": debug_values[sample_base + 1].to_bits() as i32,
                                "gx": debug_values[sample_base + 2],
                                "gy": debug_values[sample_base + 3],
                                "squared_magnitude": debug_values[sample_base + 4],
                                "resqrt_seed": debug_values[sample_base + 5],
                                "resqrt_step1": debug_values[sample_base + 6],
                                "resqrt_step2": debug_values[sample_base + 7],
                                "magnitude": debug_values[sample_base + 8],
                                "atan_ratio": debug_values[sample_base + 9],
                                "atan_base": debug_values[sample_base + 10],
                                "atan_correction": debug_values[sample_base + 11],
                                "atan_raw": debug_values[sample_base + 12],
                                "angle": debug_values[sample_base + 13],
                                "theta": debug_values[sample_base + 14],
                                "nx": debug_values[sample_base + 15],
                                "ny": debug_values[sample_base + 16],
                                "nt": debug_values[sample_base + 17],
                                "window": debug_values[sample_base + 18],
                                "fraction_x": debug_values[sample_base + 19],
                                "fraction_y": debug_values[sample_base + 20],
                                "fraction_t": debug_values[sample_base + 21],
                                "weight": debug_values[sample_base + 22],
                            })
                        })
                        .collect::<Vec<_>>();
                    serde_json::json!({
                        "feature_index": feature_index,
                        "keypoint_index": debug_keypoint_indices[target_number],
                        "orientation_slot": orientation_slot,
                        "orientation": feature.orientation,
                        "raw_histogram": stage(0),
                        "after_first_l2": stage(1),
                        "after_clip": stage(2),
                        "after_second_l2": stage(3),
                        "root_ratio": stage(4),
                        "root_sqrt": stage(5),
                        "sum": debug_values[base + 768],
                        "sample_overflow": sample_overflow,
                        "target_bin_samples": samples,
                    })
                })
                .collect::<Vec<_>>();
            let debug_path = temp.path.join("gpu-feature-stage-debug.json");
            fs::write(
                &debug_path,
                serde_json::to_vec_pretty(&debug_records).unwrap(),
            )
            .unwrap();
            let mut gpu_descriptor_payload = Vec::with_capacity(8 + actual.features.len() * 128);
            gpu_descriptor_payload.extend_from_slice(&(actual.features.len() as u64).to_le_bytes());
            for feature in &actual.features {
                gpu_descriptor_payload.extend_from_slice(&feature.descriptor);
            }
            let gpu_descriptor_path = temp.path.join("gpu.frame.desc");
            fs::write(&gpu_descriptor_path, &gpu_descriptor_payload).unwrap();
            let gpu_features = actual
                .features
                .iter()
                .map(|feature| {
                    [
                        feature.keypoint.x,
                        feature.keypoint.y,
                        feature.keypoint.sigma,
                        feature.orientation,
                    ]
                })
                .collect::<Vec<_>>();
            let gpu_features_path = temp.path.join("gpu.frame.feat.json");
            fs::write(
                &gpu_features_path,
                serde_json::to_vec(&gpu_features).unwrap(),
            )
            .unwrap();
            let binary_metadata = |binary: &Path| {
                let bytes = fs::read(binary).unwrap_or_default();
                let linked = Command::new("otool").arg("-L").arg(binary).output().ok();
                let linked_text = linked
                    .as_ref()
                    .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
                    .unwrap_or_else(|| "otool unavailable".to_owned());
                let linked_files = linked_text
                    .lines()
                    .skip(1)
                    .filter_map(|line| line.split_whitespace().next())
                    .filter(|path| path.starts_with('/'))
                    .map(|path| {
                        let path = Path::new(path);
                        let bytes = fs::read(path).unwrap_or_default();
                        serde_json::json!({
                            "path": path,
                            "exists": path.is_file(),
                            "sha256": if bytes.is_empty() { None } else { Some(crate::particle_bake::hex(&crate::particle_bake::sha256(&bytes))) },
                        })
                    })
                    .collect::<Vec<_>>();
                serde_json::json!({
                    "path": binary,
                    "sha256": crate::particle_bake::hex(&crate::particle_bake::sha256(&bytes)),
                    "otool_L": linked_text,
                    "linked_files": linked_files,
                })
            };
            let hash_file = |path: &Path| {
                let bytes = fs::read(path).unwrap_or_default();
                serde_json::json!({
                    "path": path,
                    "exists": path.is_file(),
                    "sha256": if bytes.is_empty() { None } else { Some(crate::particle_bake::hex(&crate::particle_bake::sha256(&bytes))) },
                    "bytes": bytes.len(),
                })
            };
            let orientation_trace_source =
                repository.join("tools/camera/openmvg_vlfeat_orientation_trace_v21.cpp");
            let orientation_trace_archive =
                repository.join(".tooling/build-openmvg-v2.1/Darwin-arm64-Release/libvlsift.a");
            let clang_version = Command::new("clang++")
                .arg("--version")
                .output()
                .expect("capture clang++ version for pinned orientation oracle");
            let manifest = serde_json::json!({
                "status": "captured",
                "test": "native_vlfeat_orientation_and_rootsift_match_compute_features",
                "repository": repository,
                "cwd": cwd,
                "host": {"os": std::env::consts::OS, "arch": std::env::consts::ARCH},
                "environment_whitelist": captured_environment,
                "source": hash_file(&source),
                "copied_source": hash_file(&copied_source),
                "sensor_database": hash_file(&sensor_db),
                "runtime_binaries": [binary_metadata(&image_listing), binary_metadata(&compute_features_bin)],
                "sfm_data": hash_file(&matches.join("sfm_data.json")),
                "features": hash_file(&matches.join("frame.feat")),
                "descriptors": hash_file(&matches.join("frame.desc")),
                "gpu_features": hash_file(&gpu_features_path),
                "gpu_descriptors": hash_file(&gpu_descriptor_path),
                "gpu_feature_stage_debug": hash_file(&debug_path),
                "cooperative_descriptor_stage_debug": hash_file(
                    &temp.path.join("cooperative-descriptor-stage-diagnostic.json"),
                ),
                "pinned_coordinate_window_trace": hash_file(
                    &temp.path.join("pinned-coordinate-window-trace.csv"),
                ),
                "pinned_orientation_oracle": {
                    "source": hash_file(&orientation_trace_source),
                    "archive": hash_file(&orientation_trace_archive),
                    "compiler_version": String::from_utf8_lossy(&clang_version.stdout),
                    "compile_flags": ["-std=c++17", "-O3"],
                    "include_directory": repository.join(".tooling/openMVG-v2.1/src/nonFree/sift/vl"),
                    "compile_argv": [
                        "clang++", "-std=c++17", "-O3",
                        format!("-I{}", repository.join(".tooling/openMVG-v2.1/src/nonFree/sift/vl").display()),
                        orientation_trace_source.display().to_string(),
                        orientation_trace_archive.display().to_string(), "-o",
                        temp.path.join("pinned-orientation-trace").display().to_string(),
                    ],
                    "run_argv": [
                        temp.path.join("pinned-orientation-trace").display().to_string(),
                        decoded.width.to_string(), decoded.height.to_string(),
                        temp.path.join("pinned-input-gray.u8").display().to_string(),
                        temp.path.join("pinned-orientation-trace.bin").display().to_string(),
                        temp.path.join("pinned-coordinate-window-trace.csv").display().to_string(),
                        temp.path.join("pinned-raw-descriptor-trace.csv").display().to_string(),
                        actual.features[180].orientation.to_string(),
                        actual.features[545].orientation.to_string(),
                    ],
                    "input_gray": hash_file(&temp.path.join("pinned-input-gray.u8")),
                    "trace_output": hash_file(&temp.path.join("pinned-orientation-trace.bin")),
                    "coordinate_window_trace": hash_file(&temp.path.join("pinned-coordinate-window-trace.csv")),
                    "raw_descriptor_trace": hash_file(
                        &temp.path.join("pinned-raw-descriptor-trace.csv"),
                    ),
                    "pinned_raw_histogram_reconstructed_from_ordered_contributions": true,
                    "trace_diagnostic": hash_file(&temp.path.join("pinned-coordinate-descriptor-diagnostic.json")),
                },
                "expected_feature_count": expected_features.len(),
                "gpu_feature_count": actual.features.len(),
                "common_feature_count": common,
                "geometry_tolerance_px_units": 0.02,
                "geometry_max_error": max_geometry_error,
                "geometry_mismatches": geometry_mismatches,
                "descriptor_mismatches": descriptor_mismatches,
                "descriptor_max_delta": descriptor_max_delta,
                "descriptor_mean_abs_delta": descriptor_delta_sum as f64 / (common * 128).max(1) as f64,
                "first_descriptor_difference": first_descriptor_difference,
                "all_descriptor_differences": descriptor_differences,
                "commands": command_records,
            });
            fs::write(
                temp.path.join("provenance.json"),
                serde_json::to_vec_pretty(&manifest).unwrap(),
            )
            .unwrap();
            eprintln!("VLFeat provenance retained at {}", temp.path.display());
        }
        eprintln!(
            "VLFeat full-feature diagnostic: expected={} gpu={} common={} geometry_mismatches={} geometry_max={max_geometry_error:?} descriptor_byte_mismatches={descriptor_mismatches}/{} descriptor_max_delta={} descriptor_mean_abs_delta={:.6} first_descriptor_difference={first_descriptor_difference:?}",
            expected_features.len(),
            actual.features.len(),
            common,
            geometry_mismatches,
            common * 128,
            descriptor_max_delta,
            descriptor_delta_sum as f64 / (common * 128).max(1) as f64,
        );
        assert_eq!(
            actual.features.len(),
            expected_features.len(),
            "VLFeat oriented feature count/order changed"
        );
        assert_eq!(
            geometry_mismatches, 0,
            "VLFeat keypoint/orientation records differ from pinned ComputeFeatures"
        );
        assert_eq!(
            descriptor_mismatches, 0,
            "VLFeat RootSIFT descriptor bytes differ from pinned ComputeFeatures"
        );
    }

    fn adjacent_positive_f32(value: f32, upward: bool) -> f32 {
        let bits = value.to_bits();
        f32::from_bits(if upward { bits + 1 } else { bits - 1 })
    }

    fn pinned_fast_exp_f32(value: f32) -> f32 {
        if value > 25.0 {
            return 0.0;
        }
        if value == 25.0 {
            return (-(25.0_f64)).exp() as f32;
        }
        let coordinate = f64::from(value) * (256.0 / 25.0);
        let index = coordinate.floor() as usize;
        let fraction = coordinate - index as f64;
        let a = (-(index as f64 * (25.0 / 256.0))).exp();
        let b = (-((index + 1) as f64 * (25.0 / 256.0))).exp();
        (a + fraction * (b - a)) as f32
    }

    #[test]
    fn keypoint_dispatch_grid_covers_cap_without_exceeding_dimension_limit() {
        let (x, y) = keypoint_dispatch_grid(262_144, 65_535).unwrap();
        assert_eq!((x, y), (65_535, 5));
        let last = (262_144 - 1) % x + ((262_144 - 1) / x) * x;
        assert_eq!(last, 262_143);
        assert!((x - 1) + (y - 1) * x >= 262_144);
        assert_eq!(keypoint_dispatch_grid(65_535, 65_535).unwrap(), (65_535, 1));
        assert!(keypoint_dispatch_grid(9, 0).is_err());
    }

    #[test]
    #[ignore = "requires native GPU; validates full-cap two-dimensional workgroup indexing"]
    fn native_keypoint_dispatch_grid_visits_every_capped_index_once() {
        let context = gpu_context::shared().expect("native GPU context");
        let count = 262_144u32;
        let (dispatch_x, dispatch_y) = keypoint_dispatch_grid(
            count,
            context.device.limits().max_compute_workgroups_per_dimension,
        )
        .expect("bounded two-dimensional keypoint grid");
        let params = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("VLFeat full-cap dispatch probe parameters"),
                contents: &words_as_le_bytes(&[count, dispatch_x]),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let stats = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("VLFeat full-cap dispatch compact stats"),
                contents: &words_as_le_bytes(&[0, u32::MAX, 0, 0, 0]),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            });
        let shader = context
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("VLFeat full-cap dispatch probe"),
                source: wgpu::ShaderSource::Wgsl(
                    r#"
struct Params { count: u32, dispatch_x: u32 }
@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read_write> stats: array<atomic<u32>>;
@compute @workgroup_size(64, 1, 1)
fn probe(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    if lane != 0u { return; }
    let index = group.x + group.y * params.dispatch_x;
    if index >= params.count { return; }
    atomicAdd(&stats[0], 1u);
    atomicMin(&stats[1], index);
    atomicMax(&stats[2], index);
    atomicXor(&stats[3], index);
    atomicAdd(&stats[4], index);
}
"#
                    .into(),
                ),
            });
        let pipeline = context
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("VLFeat full-cap dispatch probe pipeline"),
                layout: None,
                module: &shader,
                entry_point: Some("probe"),
                compilation_options: Default::default(),
                cache: None,
            });
        context
            .ensure_healthy()
            .expect("full-cap probe pipeline validation");
        let bindings = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("VLFeat full-cap dispatch probe bindings"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: stats.as_entire_binding(),
                    },
                ],
            });
        let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("VLFeat full-cap dispatch probe readback"),
            size: 20,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("VLFeat full-cap dispatch probe encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("VLFeat full-cap dispatch probe pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups(dispatch_x, dispatch_y, 1);
        }
        encoder.copy_buffer_to_buffer(&stats, 0, &staging, 0, 20);
        let submission = context.queue.submit([encoder.finish()]);
        context
            .ensure_healthy()
            .expect("full-cap probe submission validation");
        let bytes = map_bytes(&context, &staging, &submission).expect("full-cap probe readback");
        let values = bytes
            .chunks_exact(4)
            .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
            .collect::<Vec<_>>();
        let expected_xor = (0..count).fold(0u32, |acc, value| acc ^ value);
        let expected_sum = (0..count).fold(0u32, |acc, value| acc.wrapping_add(value));
        assert_eq!(values, [count, 0, count - 1, expected_xor, expected_sum]);
    }

    #[test]
    fn fast_exp_table_words_preserve_pinned_binary64_constants() {
        let table = fast_exp_table_data();
        assert_eq!(table.len(), 257);
        for (index, words) in table.iter().enumerate() {
            let expected = (-(index as f64 * (25.0 / 256.0))).exp().to_bits();
            let actual = u64::from(words[0]) | (u64::from(words[1]) << 32);
            assert_eq!(actual, expected, "exp table entry {index}");
        }
    }

    #[test]
    #[ignore = "requires native GPU; checks pinned double fast_expn interpolation at interval boundaries"]
    fn native_fast_exp_integer_pair_matches_pinned_f32_rounding_at_boundaries() {
        let context = gpu_context::shared().expect("native GPU context");
        let mut inputs = Vec::with_capacity(257 * 3 + 2);
        for index in 0..=256 {
            let knot = (index as f64 * (25.0 / 256.0)) as f32;
            inputs.push(knot);
            if knot > 0.0 {
                inputs.push(adjacent_positive_f32(knot, false));
            }
            if knot < 25.0 {
                inputs.push(adjacent_positive_f32(knot, true));
            }
        }
        inputs.push(adjacent_positive_f32(25.0, true));
        inputs.extend([0.0, 0.5, 1.0, 1.5, 2.0, 255.0, 256.0]);
        inputs.extend([f32::from_bits(0x3dc7_ffff), 0.097_656_25]);
        for sample in 0..=25_000 {
            inputs.push(sample as f32 / 1_000.0);
        }
        let mut state = 0x6d2b_79f5u32;
        for _ in 0..4_096 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let unit = f32::from_bits(0x3f80_0000 | (state & 0x007f_ffff)) - 1.0;
            inputs.push(unit * 25.0);
        }
        let expected = inputs
            .iter()
            .map(|value| pinned_fast_exp_f32(*value))
            .collect::<Vec<_>>();
        let input_words = inputs
            .iter()
            .map(|value| value.to_bits())
            .collect::<Vec<_>>();
        let mut integer_inputs = vec![0, 1, 2, 3, 99, 65_535, 32_768, 131_072, u32::MAX, 1 << 31];
        let mut integer_state = 0x91e1_0da5u32;
        for _ in 0..32 {
            integer_state = integer_state
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            integer_inputs.push(integer_state & 0x0003_ffff);
        }
        let integer_bytes = words_as_le_bytes(&integer_inputs);
        let table = fast_exp_table_data();
        let table_words = table
            .iter()
            .flat_map(|words| words.iter().copied())
            .collect::<Vec<_>>();
        let input_bytes = words_as_le_bytes(&input_words);
        let table_bytes = words_as_le_bytes(&table_words);
        let float_output_records = inputs.len() * 7;
        let output_bytes = ((float_output_records + integer_inputs.len()) * 16) as u64;
        let mut reservation = context
            .reserve_transient(
                input_bytes.len() as u64
                    + integer_bytes.len() as u64
                    + table_bytes.len() as u64
                    + output_bytes * 2,
                "VLFeat fast_expn boundary oracle",
            )
            .unwrap();
        let input = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Pinned fast_expn test inputs"),
                contents: &input_bytes,
                usage: wgpu::BufferUsages::STORAGE,
            });
        let table = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Pinned fast_expn double table pairs"),
                contents: &table_bytes,
                usage: wgpu::BufferUsages::STORAGE,
            });
        let integer_input = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Pinned fast_expn integer division probe inputs"),
                contents: &integer_bytes,
                usage: wgpu::BufferUsages::STORAGE,
            });
        let output = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Pinned fast_expn test output"),
            size: output_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Pinned fast_expn test readback"),
            size: output_bytes,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let pair_start = FEATURES_WGSL.find("// Binary64 emulation").unwrap();
        let exp_start = FEATURES_WGSL.find("fn fast_exp_negative").unwrap();
        let exp_end = FEATURES_WGSL.find("fn capture_histogram_stage").unwrap();
        let exp_functions = format!(
            "{}\n{}",
            &FEATURES_WGSL[pair_start..exp_start],
            &FEATURES_WGSL[exp_start..exp_end]
        );
        let shader_source = format!(
            r#"
@group(0) @binding(0) var<storage, read> inputs: array<f32>;
@group(0) @binding(1) var<storage, read> exp_table: array<vec2<u32>>;
@group(0) @binding(2) var<storage, read_write> outputs: array<vec4<u32>>;
@group(0) @binding(3) var<storage, read> integer_inputs: array<u32>;
{exp_functions}
fn trace_divide_by_three(value: f32) -> array<vec4<u32>, 7> {{
    let input_pair = pair_from_f32(value);
    let significand = pair_significand(input_pair);
    let numerator_lo = significand.lo << 2u;
    let numerator_hi = (significand.hi << 2u) | (significand.lo >> 30u);
    let chunk3 = numerator_hi >> 16u;
    let chunk2 = numerator_hi & 65535u;
    let chunk1 = numerator_lo >> 16u;
    let chunk0 = numerator_lo & 65535u;
    let partial3 = chunk3;
    let quotient3 = partial3 / 3u;
    let remainder3 = partial3 % 3u;
    let partial2 = remainder3 * 65536u + chunk2;
    let quotient2 = partial2 / 3u;
    let remainder2 = partial2 % 3u;
    let partial1 = remainder2 * 65536u + chunk1;
    let quotient1 = partial1 / 3u;
    let remainder1 = partial1 % 3u;
    let partial0 = remainder1 * 65536u + chunk0;
    let quotient0 = partial0 / 3u;
    let remainder0 = partial0 % 3u;
    let result = pair_divide_by_three(input_pair);
    var trace: array<vec4<u32>, 7>;
    trace[0] = vec4<u32>(bitcast<u32>(fast_exp_negative(value)), pair_floor_u32(input_pair), result.lo, result.hi);
    trace[1] = vec4<u32>(input_pair.lo, input_pair.hi, significand.lo, significand.hi);
    trace[2] = vec4<u32>(numerator_lo, numerator_hi, chunk3, chunk2);
    trace[3] = vec4<u32>(chunk1, chunk0, partial3, partial2);
    trace[4] = vec4<u32>(partial1, partial0, quotient3, quotient2);
    trace[5] = vec4<u32>(quotient1, quotient0, remainder3, remainder2);
    trace[6] = vec4<u32>(remainder1, remainder0, result.lo, result.hi);
    return trace;
}}
@compute @workgroup_size(64, 1, 1)
fn probe(@builtin(global_invocation_id) gid: vec3<u32>) {{
    if gid.x < arrayLength(&inputs) {{
        let value = inputs[gid.x];
        let divided = trace_divide_by_three(value);
        let base = gid.x * 7u;
        for (var item = 0u; item < 7u; item += 1u) {{ outputs[base + item] = divided[item]; }}
    }}
    if gid.x < arrayLength(&integer_inputs) {{
        let operand = integer_inputs[gid.x];
        outputs[{float_output_records}u + gid.x] = vec4<u32>(operand / 3u, operand % 3u, operand, 0u);
    }}
}}
"#
        );
        let module = context
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("VLFeat fast_expn boundary probe"),
                source: wgpu::ShaderSource::Wgsl(shader_source.clone().into()),
            });
        let pipeline = context
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("VLFeat fast_expn boundary probe"),
                layout: None,
                module: &module,
                entry_point: Some("probe"),
                compilation_options: Default::default(),
                cache: None,
            });
        let bindings = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("VLFeat fast_expn boundary probe bindings"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: input.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: table.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: output.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: integer_input.as_entire_binding(),
                    },
                ],
            });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("VLFeat fast_expn boundary probe encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("VLFeat fast_expn boundary probe dispatch"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups(
                inputs.len().max(integer_inputs.len()).div_ceil(64) as u32,
                1,
                1,
            );
        }
        encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, output_bytes);
        let submission = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&submission);
        context
            .device
            .poll(wgpu::PollType::Poll)
            .expect("GPU fast_expn submission poll");
        context
            .ensure_healthy()
            .expect("GPU fast_expn submission validation");
        let bytes = map_bytes(&context, &staging, &submission).unwrap();
        let actual = bytes
            .chunks_exact(16)
            .map(|pair| {
                [
                    u32::from_le_bytes(pair[0..4].try_into().unwrap()),
                    u32::from_le_bytes(pair[4..8].try_into().unwrap()),
                    u32::from_le_bytes(pair[8..12].try_into().unwrap()),
                    u32::from_le_bytes(pair[12..16].try_into().unwrap()),
                ]
            })
            .collect::<Vec<_>>();
        assert_eq!(actual.len(), float_output_records + integer_inputs.len());
        for (index, operand) in integer_inputs.iter().enumerate() {
            assert_eq!(
                actual[float_output_records + index],
                [operand / 3, operand % 3, *operand, 0],
                "dynamic u32 quotient/remainder differs at operand {operand}"
            );
        }
        for (index, expected) in expected.iter().enumerate() {
            let base = index * 7;
            let record = &actual[base..base + 7];
            assert_eq!(
                record[0][0],
                expected.to_bits(),
                "pinned fast_expn rounding differs at input {:?}",
                inputs[index]
            );
            assert_eq!(
                record[0][1],
                inputs[index].floor() as u32,
                "binary64 pair floor differs at input {:?}",
                inputs[index]
            );
            assert_eq!(
                u64::from(record[0][2]) | (u64::from(record[0][3]) << 32),
                (inputs[index] as f64 / 3.0).to_bits(),
                "binary64 generic divide-by-three words differ for input {:?}; trace={:?}",
                inputs[index],
                record,
            );
        }
    }

    #[test]
    #[ignore = "requires native GPU; checks exact binary64 Pair64 divide-by-three across significands"]
    fn native_pair64_divide_by_three_matches_ieee_values() {
        let context = gpu_context::shared().expect("native GPU context");
        let mut values = vec![
            f64::from_bits(0x3fb8_ffff_e000_0000),
            0.097_656_25,
            0.5,
            1.0,
            1.5,
            f64::from_bits(0x7fe0_0000_0000_0001),
        ];
        let mut state = 0x4f1b_bcdd_u32;
        for _ in 0..4_096 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let exponent = 10 + state % 2_036;
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let significand =
                u64::from(state) << 20 | u64::from(state.rotate_left(11) & 0x000f_ffff);
            let bits = (u64::from(exponent) << 52) | (significand & 0x000f_ffff_ffff_ffff);
            values.push(f64::from_bits(bits));
        }
        let input_words = values
            .iter()
            .flat_map(|value| {
                let bits = value.to_bits();
                [bits as u32, (bits >> 32) as u32]
            })
            .collect::<Vec<_>>();
        let input_bytes = words_as_le_bytes(&input_words);
        let output_size = (values.len() * 8) as u64;
        let mut reservation = context
            .reserve_transient(
                input_bytes.len() as u64 + output_size * 2,
                "VLFeat Pair64 divide-by-three native oracle",
            )
            .expect("transient reservation");
        let input = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Pair64 division oracle inputs"),
                contents: &input_bytes,
                usage: wgpu::BufferUsages::STORAGE,
            });
        let output = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Pair64 division oracle outputs"),
            size: output_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Pair64 division oracle readback"),
            size: output_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let divide_start = FEATURES_WGSL.find("fn pair_divmod_small_by_three").unwrap();
        let divide_end = FEATURES_WGSL[divide_start..]
            .find("\nfn signed_subtract_positive")
            .map(|offset| divide_start + offset)
            .unwrap();
        let source = format!(
            r#"
struct U64Pair {{ lo: u32, hi: u32 }}
@group(0) @binding(0) var<storage, read> inputs: array<vec2<u32>>;
@group(0) @binding(1) var<storage, read_write> outputs: array<vec2<u32>>;
fn pair_exponent(value: U64Pair) -> u32 {{ return (value.hi >> 20u) & 2047u; }}
fn pair_significand(value: U64Pair) -> U64Pair {{
    return U64Pair(value.lo, (value.hi & 1048575u) | 1048576u);
}}
fn pair_zero() -> U64Pair {{ return U64Pair(0u, 0u); }}
fn pair_is_zero(value: U64Pair) -> bool {{ return (value.lo | value.hi) == 0u; }}
{}
@compute @workgroup_size(64, 1, 1)
fn probe(@builtin(global_invocation_id) gid: vec3<u32>) {{
    if gid.x >= arrayLength(&inputs) {{ return; }}
    let encoded = inputs[gid.x];
    let pair = U64Pair(encoded.x, encoded.y);
    let result = pair_divide_by_three(pair);
    outputs[gid.x] = vec2<u32>(result.lo, result.hi);
}}
"#,
            &FEATURES_WGSL[divide_start..divide_end],
        );
        let module = context
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Pair64 divide-by-three oracle shader"),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
        let pipeline = context
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Pair64 divide-by-three oracle pipeline"),
                layout: None,
                module: &module,
                entry_point: Some("probe"),
                compilation_options: Default::default(),
                cache: None,
            });
        let bindings = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Pair64 divide-by-three oracle bindings"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: input.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: output.as_entire_binding(),
                    },
                ],
            });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Pair64 divide-by-three oracle encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Pair64 divide-by-three oracle pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups((values.len() as u32).div_ceil(64), 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, output_size);
        let submission = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&submission);
        context
            .ensure_healthy()
            .expect("Pair64 divide-by-three validation");
        let bytes =
            map_bytes(&context, &staging, &submission).expect("Pair64 divide-by-three readback");
        for (index, (value, words)) in values.iter().zip(bytes.chunks_exact(8)).enumerate() {
            let actual = u64::from(u32::from_le_bytes(words[0..4].try_into().unwrap()))
                | (u64::from(u32::from_le_bytes(words[4..8].try_into().unwrap())) << 32);
            let expected = (*value / 3.0).to_bits();
            assert_eq!(
                actual, expected,
                "Pair64 divide-by-three mismatch at {index}: {value:?}"
            );
        }
    }

    #[test]
    #[ignore = "requires native GPU; checks generic Pair64 division on geometry and randomized operands"]
    fn native_pair64_generic_division_matches_ieee_values() {
        let context = gpu_context::shared().expect("native GPU context");
        let two_pi = f64::from_bits(0x4019_21fb_5444_2d18);
        let mut cases = vec![
            (1.0, two_pi),
            (f64::from_bits(0x3fef_ffff_ffff_ffff), 0.5),
            (f64::from_bits(0x3fef_ffff_ffff_fffe), 0.5),
            (f64::from_bits(0x3fef_ffff_ffff_ffff), 1.0),
            (f64::from_bits(0x3fef_ffff_ffff_fffe), 1.0),
        ];
        for sigma in [0.05_f64, 0.1, 0.5, 1.0, 1.5, 3.0, 20.0] {
            let sigma_window = sigma * 1.5;
            cases.push((1.0, 2.0 * sigma_window * sigma_window));
        }
        let mut state = 0x71ce_4d83_u32;
        for _ in 0..4_096 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let numerator_exponent = 500 + state % 1_000;
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let exponent_delta = (state % 201) as i32 - 100;
            let denominator_exponent = (numerator_exponent as i32 - exponent_delta) as u32;
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let numerator_fraction =
                u64::from(state) << 20 | u64::from(state.rotate_left(9) & 0x000f_ffff);
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let denominator_fraction =
                u64::from(state) << 20 | u64::from(state.rotate_left(13) & 0x000f_ffff);
            let numerator = f64::from_bits(
                (u64::from(numerator_exponent) << 52)
                    | (numerator_fraction & 0x000f_ffff_ffff_ffff),
            );
            let denominator = f64::from_bits(
                (u64::from(denominator_exponent) << 52)
                    | (denominator_fraction & 0x000f_ffff_ffff_ffff),
            );
            cases.push((numerator, denominator));
        }
        let input_words = cases
            .iter()
            .flat_map(|(numerator, denominator)| {
                let numerator = numerator.to_bits();
                let denominator = denominator.to_bits();
                [
                    numerator as u32,
                    (numerator >> 32) as u32,
                    denominator as u32,
                    (denominator >> 32) as u32,
                ]
            })
            .collect::<Vec<_>>();
        let input_bytes = words_as_le_bytes(&input_words);
        let output_size = (cases.len() * 8) as u64;
        let mut reservation = context
            .reserve_transient(
                input_bytes.len() as u64 + output_size * 2,
                "VLFeat generic Pair64 division native oracle",
            )
            .expect("transient reservation");
        let input = context
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Pair64 generic division inputs"),
                contents: &input_bytes,
                usage: wgpu::BufferUsages::STORAGE,
            });
        let output = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Pair64 generic division outputs"),
            size: output_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let staging = context.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Pair64 generic division readback"),
            size: output_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let pair_start = FEATURES_WGSL.find("// Binary64 emulation").unwrap();
        let pair_end = FEATURES_WGSL[pair_start..]
            .find("\nfn signed_subtract_positive")
            .map(|offset| pair_start + offset)
            .unwrap();
        let source = format!(
            r#"
@group(0) @binding(0) var<storage, read> inputs: array<vec4<u32>>;
@group(0) @binding(1) var<storage, read_write> outputs: array<vec2<u32>>;
{}
@compute @workgroup_size(64, 1, 1)
fn probe(@builtin(global_invocation_id) gid: vec3<u32>) {{
    if gid.x >= arrayLength(&inputs) {{ return; }}
    let encoded = inputs[gid.x];
    let numerator = U64Pair(encoded.x, encoded.y);
    let denominator = U64Pair(encoded.z, encoded.w);
    let result = pair_divide_positive(numerator, denominator);
    outputs[gid.x] = vec2<u32>(result.lo, result.hi);
}}
"#,
            &FEATURES_WGSL[pair_start..pair_end],
        );
        let module = context
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Pair64 generic division oracle shader"),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
        let pipeline = context
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("Pair64 generic division oracle pipeline"),
                layout: None,
                module: &module,
                entry_point: Some("probe"),
                compilation_options: Default::default(),
                cache: None,
            });
        let bindings = context
            .device
            .create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Pair64 generic division oracle bindings"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: input.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: output.as_entire_binding(),
                    },
                ],
            });
        let mut encoder = context
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Pair64 generic division oracle encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Pair64 generic division oracle pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bindings, &[]);
            pass.dispatch_workgroups((cases.len() as u32).div_ceil(64), 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &staging, 0, output_size);
        let submission = context.queue.submit([encoder.finish()]);
        reservation.track_submission(&submission);
        context
            .ensure_healthy()
            .expect("Pair64 generic division validation");
        let bytes =
            map_bytes(&context, &staging, &submission).expect("Pair64 generic division readback");
        for (index, ((numerator, denominator), words)) in
            cases.iter().zip(bytes.chunks_exact(8)).enumerate()
        {
            let actual = u64::from(u32::from_le_bytes(words[0..4].try_into().unwrap()))
                | (u64::from(u32::from_le_bytes(words[4..8].try_into().unwrap())) << 32);
            let expected = (numerator / denominator).to_bits();
            assert_eq!(
                actual, expected,
                "Pair64 generic division mismatch at {index}: {numerator:?} / {denominator:?}"
            );
        }
    }
}
