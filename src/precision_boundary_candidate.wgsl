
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
