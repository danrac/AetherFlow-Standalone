// Exact-order GPU prototype for alpha-weighted particle emission.
//
// The host supplies either packed decoded bytes (mode 0), packed RGBA32F
// linear samples (mode 1), or a resident RGBA32F precomp texture (mode 2).
// `alpha8_weights` is a 256-entry table of exact binary64 encodings for
// `f64(byte) / 255.0`; it is constant-sized host metadata, not per-pixel work.
//
// One invocation intentionally scans pixels in row-major order and performs
// a software binary64 add after every sample, matching the existing CPU CDF's
// rounding order. This is the correctness baseline; its serial cost must be
// measured before production use or replacement with a candidate/resolver
// fast path.

struct U64Pair {
    lo: u32,
    hi: u32,
}

struct Params {
    dims: vec4<u32>,   // width, height, pixel count, mode (0 bytes, 1 f32, 2 texture, 3 thumb8, 4 thumb-f32)
    source: vec4<u32>, // byte channels, alpha byte index, unused, unused
    limits: vec4<u32>, // threshold count, unused, unused, unused
}

@group(0) @binding(0) var<storage, read> source_words: array<u32>;
@group(0) @binding(1) var source_texture: texture_2d<f32>;
@group(0) @binding(2) var<storage, read> alpha8_weights: array<U64Pair>;
@group(0) @binding(3) var<storage, read_write> results: array<u32>;
@group(0) @binding(4) var<storage, read> thresholds: array<U64Pair>;
@group(0) @binding(5) var<uniform> params: Params;
@group(0) @binding(6) var<storage, read> thumbnail_weights: array<u32>;

fn zero64() -> U64Pair {
    return U64Pair(0u, 0u);
}

fn is_zero64(value: U64Pair) -> bool {
    return (value.lo | value.hi) == 0u;
}

fn f64_exponent(value: U64Pair) -> u32 {
    return (value.hi >> 20u) & 2047u;
}

fn f64_significand(value: U64Pair) -> U64Pair {
    return U64Pair(value.lo, (value.hi & 1048575u) | 1048576u);
}

fn shift_right_jam(value: U64Pair, shift: u32) -> U64Pair {
    if shift == 0u { return value; }
    var result = zero64();
    var lost = false;
    if shift < 32u {
        let mask = (1u << shift) - 1u;
        lost = (value.lo & mask) != 0u;
        result.lo = (value.lo >> shift) | (value.hi << (32u - shift));
        result.hi = value.hi >> shift;
    } else if shift == 32u {
        lost = value.lo != 0u;
        result.lo = value.hi;
    } else if shift < 64u {
        let high_shift = shift - 32u;
        let mask = (1u << high_shift) - 1u;
        lost = value.lo != 0u || (value.hi & mask) != 0u;
        result.lo = value.hi >> high_shift;
    } else {
        lost = !is_zero64(value);
    }
    if lost { result.lo |= 1u; }
    return result;
}

fn add64_positive(left: U64Pair, right: U64Pair) -> U64Pair {
    if is_zero64(left) { return right; }
    if is_zero64(right) { return left; }

    var a = left;
    var b = right;
    var exp_a = f64_exponent(a);
    var exp_b = f64_exponent(b);
    if exp_a < exp_b || (exp_a == exp_b && (a.hi < b.hi || (a.hi == b.hi && a.lo < b.lo))) {
        let swap = a;
        a = b;
        b = swap;
        exp_a = f64_exponent(a);
        exp_b = f64_exponent(b);
    }

    let sig_a = f64_significand(a);
    let sig_b = f64_significand(b);
    var ext_a = U64Pair(sig_a.lo << 3u, (sig_a.hi << 3u) | (sig_a.lo >> 29u));
    var ext_b = U64Pair(sig_b.lo << 3u, (sig_b.hi << 3u) | (sig_b.lo >> 29u));
    ext_b = shift_right_jam(ext_b, exp_a - exp_b);

    let low_sum = ext_a.lo + ext_b.lo;
    let carry = select(0u, 1u, low_sum < ext_a.lo);
    var sum = U64Pair(low_sum, ext_a.hi + ext_b.hi + carry);
    var result_exp = exp_a;
    if (sum.hi & 16777216u) != 0u {
        sum = shift_right_jam(sum, 1u);
        result_exp += 1u;
    }

    var significand = U64Pair(
        (sum.lo >> 3u) | (sum.hi << 29u),
        sum.hi >> 3u,
    );
    let round_bits = sum.lo & 7u;
    let odd = (significand.lo & 1u) != 0u;
    if round_bits > 4u || (round_bits == 4u && odd) {
        let rounded_low = significand.lo + 1u;
        let rounded_carry = select(0u, 1u, rounded_low == 0u);
        significand.lo = rounded_low;
        significand.hi += rounded_carry;
    }
    if significand.hi >= 2097152u {
        significand = shift_right_jam(significand, 1u);
        result_exp += 1u;
    }
    return U64Pair(significand.lo, (result_exp << 20u) | (significand.hi & 1048575u));
}

fn f64_from_f32(value: f32) -> U64Pair {
    let bits = bitcast<u32>(value);
    let sign = bits >> 31u;
    let exponent = (bits >> 23u) & 255u;
    var fraction = bits & 8388607u;
    if exponent == 0u && fraction == 0u { return zero64(); }

    var double_exponent = 0u;
    if exponent != 0u {
        double_exponent = exponent + 896u;
    } else {
        var highest = 0u;
        for (var bit = 0u; bit < 23u; bit += 1u) {
            if (fraction >= (1u << bit)) { highest = bit; }
        }
        let shift = 23u - highest;
        fraction <<= shift;
        double_exponent = highest + 874u;
    }
    // Drop the normalized hidden bit before encoding the f64 payload. It is
    // implicit for normal f64 values and otherwise corrupts the exponent.
    fraction &= 8388607u;
    let low = fraction << 29u;
    let high_fraction = fraction >> 3u;
    return U64Pair(low, (sign << 31u) | (double_exponent << 20u) | high_fraction);
}

fn weight_at(index: u32) -> U64Pair {
    if params.dims.w == 0u {
        let byte_offset = index * params.source.x + params.source.y;
        let word = source_words[byte_offset >> 2u];
        let shift = (byte_offset & 3u) * 8u;
        let alpha = (word >> shift) & 255u;
        return alpha8_weights[alpha];
    }
    if params.dims.w == 1u {
        return f64_from_f32(bitcast<f32>(source_words[index * 4u + 3u]));
    }
    if params.dims.w == 3u {
        return alpha8_weights[thumbnail_weights[index] & 255u];
    }
    if params.dims.w == 4u {
        return f64_from_f32(bitcast<f32>(thumbnail_weights[index]));
    }
    let point = textureLoad(source_texture, vec2<i32>(i32(index % params.dims.x), i32(index / params.dims.x)), 0);
    return f64_from_f32(point.a);
}

@compute @workgroup_size(1, 1, 1)
fn total_exact(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x != 0u { return; }
    var cumulative = zero64();
    for (var index = 0u; index < params.dims.z; index += 1u) {
        if params.dims.w == 1u || params.dims.w == 2u || params.dims.w == 4u {
            var alpha = 0.0;
            if params.dims.w == 1u {
                alpha = bitcast<f32>(source_words[index * 4u + 3u]);
            } else if params.dims.w == 4u {
                alpha = bitcast<f32>(thumbnail_weights[index]);
            } else {
                let point = textureLoad(source_texture, vec2<i32>(i32(index % params.dims.x), i32(index / params.dims.x)), 0);
                alpha = point.a;
            }
            let exponent = bitcast<u32>(alpha) & 2139095040u;
            if exponent == 2139095040u || alpha < 0.0 || alpha > 1.0 {
                results[2] = 1u;
                return;
            }
        }
        cumulative = add64_positive(cumulative, weight_at(index));
    }
    results[0] = cumulative.lo;
    results[1] = cumulative.hi;
}

@compute @workgroup_size(1, 1, 1)
fn select_exact(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x != 0u { return; }
    var cumulative = zero64();
    var threshold_index = 0u;
    for (var index = 0u; index < params.dims.z; index += 1u) {
        cumulative = add64_positive(cumulative, weight_at(index));
        while threshold_index < params.limits.x {
            let threshold = thresholds[threshold_index];
            let greater = f64_exponent(cumulative) > f64_exponent(threshold)
                || (f64_exponent(cumulative) == f64_exponent(threshold)
                    && (cumulative.hi > threshold.hi
                        || (cumulative.hi == threshold.hi && cumulative.lo > threshold.lo)));
            if !greater { break; }
            results[3u + threshold_index] = index;
            threshold_index += 1u;
        }
        if threshold_index >= params.limits.x { break; }
    }
    while threshold_index < params.limits.x {
        results[3u + threshold_index] = params.dims.z - 1u;
        threshold_index += 1u;
    }
}
