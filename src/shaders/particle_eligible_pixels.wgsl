struct Params {
    dims: vec4<u32>,      // width, height, pixel count, sample format
    source: vec4<u32>,    // channels, alpha channel, u8 cutoff, workgroup count
    threshold: vec4<u32>, // exact f64 threshold bits, low word first
    source_dims: vec4<u32>, // source width, height, sample bits, opaque alpha
}

@group(0) @binding(0) var<storage, read> source_words: array<u32>;
@group(0) @binding(1) var<storage, read_write> flags: array<u32>;
@group(0) @binding(2) var<storage, read_write> group_counts: array<atomic<u32>>;
@group(0) @binding(3) var<storage, read> group_offsets: array<u32>;
@group(0) @binding(4) var<storage, read_write> output_indices: array<u32>;
@group(0) @binding(5) var<uniform> params: Params;
@group(0) @binding(6) var<storage, read_write> thumbnail_weights: array<u32>;

var<workgroup> prefix: array<u32, 256>;
var<workgroup> invalid_input: atomic<u32>;

fn source_byte(index: u32) -> u32 {
    let word = source_words[index >> 2u];
    return (word >> ((index & 3u) * 8u)) & 255u;
}

fn source_u16(index: u32) -> u32 {
    return source_byte(index) | (source_byte(index + 1u) << 8u);
}

fn raw_alpha(x: u32, y: u32) -> u32 {
    if params.source_dims.w != 0u { return select(255u, 65535u, params.source_dims.z == 16u); }
    let index = (y * params.source_dims.x + x) * params.source.x + params.source.y;
    if params.source_dims.z == 8u { return source_byte(index); }
    return source_u16(index * 2u);
}

fn thumb_sample(alpha: f32) -> u32 {
    let maximum = select(255.0, 65535.0, params.source_dims.z == 16u);
    return u32(clamp(trunc(alpha), 0.0, maximum));
}

fn thumbnail_alpha(x: u32, y: u32) -> u32 {
    let sw = params.source_dims.x;
    let sh = params.source_dims.y;
    let dw = params.dims.x;
    let dh = params.dims.y;
    let xr = f32(sw) / f32(dw);
    let yr = f32(sh) / f32(dh);
    let leftf = f32(x) * xr;
    let rightf = leftf + xr;
    let bottomf = f32(y) * yr;
    let topf = bottomf + yr;
    let left = min(u32(ceil(leftf)), sw - 1u);
    let right = min(max(u32(ceil(rightf)), left), sw);
    let bottom = min(u32(ceil(bottomf)), sh - 1u);
    let top = min(max(u32(ceil(topf)), bottom), sh);
    if bottom != top && left != right {
        var sum = 0u;
        for (var sy = bottom; sy < top; sy += 1u) {
            for (var sx = left; sx < right; sx += 1u) {
                sum += raw_alpha(sx, sy);
            }
        }
        let n = (right - left) * (top - bottom);
        return (sum + n / 2u) / n;
    }
    if bottom != top {
        let fraction = (fract(leftf) + fract(rightf)) / 2.0;
        var a = 0u;
        var b = 0u;
        for (var sy = bottom; sy < top; sy += 1u) {
            a += raw_alpha(right - 1u, sy);
            b += raw_alpha(right, sy);
        }
        let rows = f32(top - bottom);
        let value = ((1.0 - fraction) / rows) * f32(a) + (fraction / rows) * f32(b);
        return thumb_sample(value);
    }
    if left != right {
        let fraction = (fract(topf) + fract(bottomf)) / 2.0;
        var a = 0u;
        var b = 0u;
        for (var sx = left; sx < right; sx += 1u) {
            a += raw_alpha(sx, top - 1u);
            b += raw_alpha(sx, top);
        }
        let columns = f32(right - left);
        let value = ((1.0 - fraction) / columns) * f32(a) + (fraction / columns) * f32(b);
        return thumb_sample(value);
    }
    let hfrac = (fract(leftf) + fract(rightf)) / 2.0;
    let vfrac = (fract(topf) + fract(bottomf)) / 2.0;
    let x0 = right - 1u;
    let y0 = top - 1u;
    let bl = f32(raw_alpha(x0, y0));
    let tl = f32(raw_alpha(x0, y0 + 1u));
    let br = f32(raw_alpha(x0 + 1u, y0));
    let tr = f32(raw_alpha(x0 + 1u, y0 + 1u));
    let fact_tr = vfrac * hfrac;
    let fact_tl = vfrac * (1.0 - hfrac);
    let fact_br = (1.0 - vfrac) * hfrac;
    let fact_bl = (1.0 - vfrac) * (1.0 - hfrac);
    return thumb_sample(fact_br * br + fact_tr * tr + fact_bl * bl + fact_tl * tl);
}

struct Pair64 {
    lo: u32,
    hi: u32,
}

fn f64_from_f32(value: f32) -> Pair64 {
    let bits = bitcast<u32>(value);
    let sign = bits >> 31u;
    let exponent = (bits >> 23u) & 255u;
    var fraction = bits & 8388607u;
    if exponent == 0u && fraction == 0u { return Pair64(0u, 0u); }
    var double_exponent = 0u;
    if exponent != 0u {
        double_exponent = exponent + 896u;
    } else {
        var highest = 0u;
        for (var bit = 0u; bit < 23u; bit += 1u) {
            if fraction >= (1u << bit) { highest = bit; }
        }
        fraction <<= 23u - highest;
        double_exponent = highest + 874u;
    }
    fraction &= 8388607u;
    return Pair64(fraction << 29u, (sign << 31u) | (double_exponent << 20u) | (fraction >> 3u));
}

fn greater_than_threshold(value: Pair64) -> bool {
    let threshold_hi = params.threshold.y;
    let threshold_lo = params.threshold.x;
    return value.hi > threshold_hi || (value.hi == threshold_hi && value.lo > threshold_lo);
}

fn pair_is_zero(value: Pair64) -> bool {
    return (value.lo | (value.hi & 2147483647u)) == 0u;
}

fn pair_magnitude(value: Pair64) -> Pair64 {
    return Pair64(value.lo, value.hi & 2147483647u);
}

fn pair_exponent(value: Pair64) -> u32 {
    return (value.hi >> 20u) & 2047u;
}

fn pair_significand(value: Pair64) -> Pair64 {
    return Pair64(value.lo, (value.hi & 1048575u) | 1048576u);
}

fn pair_shift_right_jam(value: Pair64, shift: u32) -> Pair64 {
    if shift == 0u { return value; }
    var result = Pair64(0u, 0u);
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
        lost = !pair_is_zero(value);
    }
    if lost { result.lo |= 1u; }
    return result;
}

fn pair_add_positive(left: Pair64, right: Pair64) -> Pair64 {
    if pair_is_zero(left) { return right; }
    if pair_is_zero(right) { return left; }
    var a = pair_magnitude(left);
    var b = pair_magnitude(right);
    var exp_a = pair_exponent(a);
    var exp_b = pair_exponent(b);
    if exp_a < exp_b || (exp_a == exp_b && (a.hi < b.hi || (a.hi == b.hi && a.lo < b.lo))) {
        let swap = a;
        a = b;
        b = swap;
        exp_a = pair_exponent(a);
        exp_b = pair_exponent(b);
    }
    let sig_a = pair_significand(a);
    let sig_b = pair_significand(b);
    let ext_a = Pair64(sig_a.lo << 3u, (sig_a.hi << 3u) | (sig_a.lo >> 29u));
    var ext_b = Pair64(sig_b.lo << 3u, (sig_b.hi << 3u) | (sig_b.lo >> 29u));
    ext_b = pair_shift_right_jam(ext_b, exp_a - exp_b);
    let low_sum = ext_a.lo + ext_b.lo;
    let carry = select(0u, 1u, low_sum < ext_a.lo);
    var sum = Pair64(low_sum, ext_a.hi + ext_b.hi + carry);
    var exponent = exp_a;
    if (sum.hi & 16777216u) != 0u {
        sum = pair_shift_right_jam(sum, 1u);
        exponent += 1u;
    }
    var significand = Pair64((sum.lo >> 3u) | (sum.hi << 29u), sum.hi >> 3u);
    let round_bits = sum.lo & 7u;
    if round_bits > 4u || (round_bits == 4u && (significand.lo & 1u) != 0u) {
        let rounded_low = significand.lo + 1u;
        significand.hi += select(0u, 1u, rounded_low == 0u);
        significand.lo = rounded_low;
    }
    if significand.hi >= 2097152u {
        significand = pair_shift_right_jam(significand, 1u);
        exponent += 1u;
    }
    return Pair64(significand.lo, (exponent << 20u) | (significand.hi & 1048575u));
}

fn pair_subtract_positive(left: Pair64, right: Pair64) -> Pair64 {
    let exp_a = pair_exponent(left);
    let exp_b = pair_exponent(right);
    let sig_a = pair_significand(left);
    let sig_b = pair_significand(right);
    let ext_a = Pair64(sig_a.lo << 3u, (sig_a.hi << 3u) | (sig_a.lo >> 29u));
    var ext_b = Pair64(sig_b.lo << 3u, (sig_b.hi << 3u) | (sig_b.lo >> 29u));
    ext_b = pair_shift_right_jam(ext_b, exp_a - exp_b);
    let low = ext_a.lo - ext_b.lo;
    let borrow = select(0u, 1u, ext_a.lo < ext_b.lo);
    var difference = Pair64(low, ext_a.hi - ext_b.hi - borrow);
    var exponent = exp_a;
    for (var normalize_step = 0u; normalize_step < 64u; normalize_step += 1u) {
        if (pair_is_zero(difference) || (difference.hi & 8388608u) != 0u) { break; }
        difference = Pair64(difference.lo << 1u, (difference.hi << 1u) | (difference.lo >> 31u));
        exponent -= 1u;
    }
    if pair_is_zero(difference) || (difference.hi & 8388608u) == 0u { return Pair64(0u, 0u); }
    var significand = Pair64(
        (difference.lo >> 3u) | (difference.hi << 29u),
        difference.hi >> 3u,
    );
    let round_bits = difference.lo & 7u;
    if round_bits > 4u || (round_bits == 4u && (significand.lo & 1u) != 0u) {
        let rounded_low = significand.lo + 1u;
        significand.hi += select(0u, 1u, rounded_low == 0u);
        significand.lo = rounded_low;
    }
    return Pair64(significand.lo, (exponent << 20u) | (significand.hi & 1048575u));
}

fn pair_add_signed(left: Pair64, right: Pair64) -> Pair64 {
    if pair_is_zero(left) { return right; }
    if pair_is_zero(right) { return left; }
    let left_sign = left.hi >> 31u;
    let right_sign = right.hi >> 31u;
    let a = pair_magnitude(left);
    let b = pair_magnitude(right);
    if left_sign == right_sign {
        var result = pair_add_positive(a, b);
        result.hi |= left_sign << 31u;
        return result;
    }
    let exp_a = pair_exponent(a);
    let exp_b = pair_exponent(b);
    let a_larger = exp_a > exp_b || (exp_a == exp_b && (a.hi > b.hi || (a.hi == b.hi && a.lo >= b.lo)));
    if exp_a == exp_b && a.hi == b.hi && a.lo == b.lo { return Pair64(0u, 0u); }
    var result: Pair64;
    if a_larger {
        result = pair_subtract_positive(a, b);
    } else {
        result = pair_subtract_positive(b, a);
    }
    result.hi |= select(right_sign, left_sign, a_larger) << 31u;
    return result;
}

fn pair_shift_left(value: Pair64, shift: u32) -> Pair64 {
    if shift == 0u { return value; }
    if shift < 32u {
        return Pair64(value.lo << shift, (value.hi << shift) | (value.lo >> (32u - shift)));
    }
    return Pair64(0u, value.lo << (shift - 32u));
}

fn pair_bit(value: Pair64, bit: u32) -> u32 {
    if bit >= 64u { return 0u; }
    if bit < 32u { return (value.lo >> bit) & 1u; }
    return (value.hi >> (bit - 32u)) & 1u;
}

fn pair_div_u32(value: Pair64, divisor: u32) -> Pair64 {
    if divisor == 0u {
        atomicStore(&invalid_input, 1u);
        return Pair64(0u, 0u);
    }
    if pair_is_zero(value) || divisor == 1u { return value; }
    let sign = value.hi >> 31u;
    let source_exp = pair_exponent(value);
    let significand = pair_significand(pair_magnitude(value));
    var quotient = Pair64(0u, 0u);
    var remainder = 0u;
    for (var bit = 52i; bit >= 0i; bit -= 1i) {
        remainder = remainder * 2u + pair_bit(significand, u32(bit));
        if remainder >= divisor {
            remainder -= divisor;
            let mask = 1u << (u32(bit) & 31u);
            if bit < 32 { quotient.lo |= mask; } else { quotient.hi |= mask; }
        }
    }
    var exponent = source_exp;
    while (quotient.hi & 1048576u) == 0u {
        remainder *= 2u;
        let next = select(0u, 1u, remainder >= divisor);
        if next != 0u { remainder -= divisor; }
        quotient = pair_shift_left(quotient, 1u);
        quotient.lo |= next;
        exponent -= 1u;
    }
    var extended = quotient;
    for (var guard = 0u; guard < 3u; guard += 1u) {
        remainder *= 2u;
        let next = select(0u, 1u, remainder >= divisor);
        if next != 0u { remainder -= divisor; }
        extended = pair_shift_left(extended, 1u);
        extended.lo |= next;
    }
    if remainder != 0u { extended.lo |= 1u; }
    var rounded = Pair64((extended.lo >> 3u) | (extended.hi << 29u), extended.hi >> 3u);
    let round_bits = extended.lo & 7u;
    if round_bits > 4u || (round_bits == 4u && (rounded.lo & 1u) != 0u) {
        let rounded_low = rounded.lo + 1u;
        rounded.hi += select(0u, 1u, rounded_low == 0u);
        rounded.lo = rounded_low;
    }
    if rounded.hi >= 2097152u {
        rounded = pair_shift_right_jam(rounded, 1u);
        exponent += 1u;
    }
    return Pair64(rounded.lo, (sign << 31u) | (exponent << 20u) | (rounded.hi & 1048575u));
}

// Native GPU oracle for the integer-backed IEEE-754 helpers. Each input is
// one f32 numerator followed by a u32 divisor; output is the f32 bit pattern.
@compute @workgroup_size(256, 1, 1)
fn pair_divide_probe(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    if lane == 0u { atomicStore(&invalid_input, 0u); }
    workgroupBarrier();
    let index = gid.x;
    if index < params.dims.z {
        let numerator = bitcast<f32>(source_words[index * 2u]);
        let divisor = source_words[index * 2u + 1u];
        let value = pair_div_u32(f64_from_f32(numerator), divisor);
        flags[index] = bitcast<u32>(pair_to_f32(value));
    }
    workgroupBarrier();
    if lane == 0u { atomicStore(&group_counts[0], atomicLoad(&invalid_input)); }
}

fn pair_to_f32(value: Pair64) -> f32 {
    if pair_is_zero(value) { return 0.0; }
    let sign = value.hi >> 31u;
    let exponent = pair_exponent(value);
    let significand = pair_significand(pair_magnitude(value));
    let shift = select(29u + (897u - exponent), 29u, exponent >= 897u);
    var rounded = Pair64(0u, 0u);
    if shift < 32u {
        rounded = Pair64((significand.lo >> shift) | (significand.hi << (32u - shift)), significand.hi >> shift);
    } else if shift == 32u {
        rounded.lo = significand.hi;
    } else if shift < 64u {
        rounded.lo = significand.hi >> (shift - 32u);
    }
    let guard_bit = select(pair_bit(significand, shift - 1u), 0u, shift == 0u);
    var sticky = false;
    for (var bit = 0u; bit < 64u; bit += 1u) {
        if bit + 1u < shift && pair_bit(significand, bit) != 0u { sticky = true; }
    }
    let odd = (rounded.lo & 1u) != 0u;
    if guard_bit != 0u && (sticky || odd) { rounded.lo += 1u; }
    var float_exp = 0u;
    var mantissa = rounded.lo;
    if exponent >= 897u {
        float_exp = exponent - 896u;
        if mantissa >= 16777216u { mantissa >>= 1u; float_exp += 1u; }
        mantissa &= 8388607u;
    }
    return bitcast<f32>((sign << 31u) | (float_exp << 23u) | mantissa);
}

fn raw_float_alpha(x: u32, y: u32) -> f32 {
    let base = (y * params.source_dims.x + x) * params.source.x;
    var alpha = 1.0;
    for (var channel = 0u; channel < params.source.x; channel += 1u) {
        let value = bitcast<f32>(source_words[base + channel]);
        if (bitcast<u32>(value) & 2139095040u) == 2139095040u {
            atomicStore(&invalid_input, 1u);
        }
        if channel == params.source.y && params.source_dims.w == 0u {
            alpha = value;
        }
    }
    return alpha;
}

// Preserve in-range source bits on an unresized 32-bit thumbnail. Arithmetic
// clamp can flush a valid subnormal alpha on some GPU backends, while the
// legacy CPU path carries that f32 value into its f64 CDF unchanged.
fn raw_float_alpha_bits(x: u32, y: u32) -> u32 {
    let base = (y * params.source_dims.x + x) * params.source.x;
    var alpha_bits = 1065353216u;
    if params.source_dims.w == 0u {
        alpha_bits = source_words[base + params.source.y];
    }
    for (var channel = 0u; channel < params.source.x; channel += 1u) {
        let bits = source_words[base + channel];
        if (bits & 2139095040u) == 2139095040u {
            atomicStore(&invalid_input, 1u);
        }
    }
    if (alpha_bits & 2147483647u) == 0u { return 0u; }
    if (alpha_bits >> 31u) != 0u { return 0u; }
    if alpha_bits > 1065353216u { return 1065353216u; }
    return alpha_bits;
}

fn thumbnail_float_alpha(x: u32, y: u32) -> f32 {
    let sw = params.source_dims.x;
    let sh = params.source_dims.y;
    let dw = params.dims.x;
    let dh = params.dims.y;
    let xr = f32(sw) / f32(dw);
    let yr = f32(sh) / f32(dh);
    let leftf = f32(x) * xr;
    let rightf = leftf + xr;
    let bottomf = f32(y) * yr;
    let topf = bottomf + yr;
    let left = min(u32(ceil(leftf)), sw - 1u);
    let right = min(max(u32(ceil(rightf)), left), sw);
    let bottom = min(u32(ceil(bottomf)), sh - 1u);
    let top = min(max(u32(ceil(topf)), bottom), sh);
    if bottom != top && left != right {
        var sum = Pair64(0u, 0u);
        for (var sy = bottom; sy < top; sy += 1u) {
            for (var sx = left; sx < right; sx += 1u) {
                sum = pair_add_signed(sum, f64_from_f32(raw_float_alpha(sx, sy)));
            }
        }
        let count = (right - left) * (top - bottom);
        // `ThumbnailSum` adds n / 2 in the accumulator type (f64 here), so
        // odd sample counts retain the half unit before division.
        let rounded = pair_add_signed(sum, f64_from_f32(f32(count) / 2.0));
        return pair_to_f32(pair_div_u32(rounded, count));
    }
    if bottom != top {
        let fraction = (fract(leftf) + fract(rightf)) / 2.0;
        var a = Pair64(0u, 0u);
        var b = Pair64(0u, 0u);
        for (var sy = bottom; sy < top; sy += 1u) {
            a = pair_add_signed(a, f64_from_f32(raw_float_alpha(right - 1u, sy)));
            b = pair_add_signed(b, f64_from_f32(raw_float_alpha(right, sy)));
        }
        let rows = f32(top - bottom);
        let fact_right = fraction / rows;
        let fact_left = (1.0 - fraction) / rows;
        return fact_left * pair_to_f32(a) + fact_right * pair_to_f32(b);
    }
    if left != right {
        let fraction = (fract(topf) + fract(bottomf)) / 2.0;
        var a = Pair64(0u, 0u);
        var b = Pair64(0u, 0u);
        for (var sx = left; sx < right; sx += 1u) {
            a = pair_add_signed(a, f64_from_f32(raw_float_alpha(sx, top - 1u)));
            b = pair_add_signed(b, f64_from_f32(raw_float_alpha(sx, top)));
        }
        let columns = f32(right - left);
        let fact_top = fraction / columns;
        let fact_bottom = (1.0 - fraction) / columns;
        return fact_bottom * pair_to_f32(a) + fact_top * pair_to_f32(b);
    }
    let vertical = (fract(topf) + fract(bottomf)) / 2.0;
    let horizontal = (fract(leftf) + fract(rightf)) / 2.0;
    let x0 = right - 1u;
    let y0 = top - 1u;
    let bl = raw_float_alpha(x0, y0);
    let tl = raw_float_alpha(x0, y0 + 1u);
    let br = raw_float_alpha(x0 + 1u, y0);
    let tr = raw_float_alpha(x0 + 1u, y0 + 1u);
    let fact_tr = vertical * horizontal;
    let fact_tl = vertical * (1.0 - horizontal);
    let fact_br = (1.0 - vertical) * horizontal;
    let fact_bl = (1.0 - vertical) * (1.0 - horizontal);
    return fact_br * br + fact_tr * tr + fact_bl * bl + fact_tl * tl;
}

fn pixel_flag(index: u32) -> u32 {
    if index >= params.dims.z { return 0u; }
    let format = params.dims.w;
    if format == 8u || format == 9u {
        let alpha = thumbnail_alpha(index % params.dims.x, index / params.dims.x);
        if format == 8u {
            return select(0u, 1u, alpha >= params.source.z);
        }
        let value = f32(alpha) / 65535.0;
        return select(0u, 1u, greater_than_threshold(f64_from_f32(value)));
    }
    if format == 10u {
        let alpha = clamp(thumbnail_float_alpha(index % params.dims.x, index / params.dims.x), 0.0, 1.0);
        return select(0u, 1u, greater_than_threshold(f64_from_f32(alpha)));
    }
    if format == 3u || format == 4u {
        if format == 4u {
            let sample_base = index * params.source.x;
            for (var channel = 0u; channel < params.source.x; channel += 1u) {
                let value = bitcast<f32>(source_words[sample_base + channel]);
                if (bitcast<u32>(value) & 2139095040u) == 2139095040u {
                    atomicStore(&invalid_input, 1u);
                    return 0u;
                }
            }
        }
        return select(
            0u,
            1u,
            greater_than_threshold(Pair64(0u, 0x3FF00000u)),
        );
    }
    let sample_index = index * params.source.x + params.source.y;
    if format == 0u {
        return select(0u, 1u, source_byte(sample_index) >= params.source.z);
    }
    if format == 5u {
        let alpha = clamp(f32(source_u16(sample_index * 2u)) / 65535.0, 0.0, 1.0);
        return select(0u, 1u, greater_than_threshold(f64_from_f32(alpha)));
    }
    let sample_base = index * params.source.x;
    var alpha = 0.0;
    for (var channel = 0u; channel < params.source.x; channel += 1u) {
        let value = bitcast<f32>(source_words[sample_base + channel]);
        if (bitcast<u32>(value) & 2139095040u) == 2139095040u {
            atomicStore(&invalid_input, 1u);
            return 0u;
        }
        if channel == params.source.y { alpha = value; }
    }
    alpha = clamp(alpha, 0.0, 1.0);
    return select(0u, 1u, greater_than_threshold(f64_from_f32(alpha)));
}

@compute @workgroup_size(256, 1, 1)
fn build_thumbnail_weights(@builtin(workgroup_id) wid: vec3<u32>, @builtin(global_invocation_id) gid: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    if lane == 0u { atomicStore(&invalid_input, 0u); }
    workgroupBarrier();
    let index = gid.x;
    if index < params.dims.z {
        let x = index % params.dims.x;
        let y = index / params.dims.x;
        let format = params.dims.w;
        if format == 8u {
            thumbnail_weights[index] = thumbnail_alpha(x, y);
        } else if format == 9u {
            let alpha = f32(thumbnail_alpha(x, y)) / 65535.0;
            thumbnail_weights[index] = bitcast<u32>(clamp(alpha, 0.0, 1.0));
        } else if format == 10u {
            if params.source_dims.x != params.dims.x || params.source_dims.y != params.dims.y {
                let alpha = thumbnail_float_alpha(x, y);
                thumbnail_weights[index] = bitcast<u32>(clamp(alpha, 0.0, 1.0));
            } else {
                thumbnail_weights[index] = raw_float_alpha_bits(x, y);
            }
        }
    }
    workgroupBarrier();
    if lane == 0u { atomicStore(&group_counts[wid.x], atomicLoad(&invalid_input)); }
}

@compute @workgroup_size(256, 1, 1)
fn classify(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    if lane == 0u { atomicStore(&invalid_input, 0u); }
    workgroupBarrier();
    let index = wid.x * 256u + lane;
    let eligible = pixel_flag(index);
    if index < params.dims.z { flags[index] = eligible; }
    prefix[lane] = eligible;
    workgroupBarrier();
    for (var step = 1u; step < 256u; step <<= 1u) {
        var addend = 0u;
        if lane >= step { addend = prefix[lane - step]; }
        workgroupBarrier();
        prefix[lane] += addend;
        workgroupBarrier();
    }
    if lane == 0u { atomicStore(&group_counts[wid.x], prefix[255u]); }
    if lane == 0u && atomicLoad(&invalid_input) != 0u {
        atomicStore(&group_counts[params.source.w], 1u);
    }
}

@compute @workgroup_size(256, 1, 1)
fn scatter(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    let index = wid.x * 256u + lane;
    var eligible = 0u;
    if index < params.dims.z { eligible = flags[index]; }
    prefix[lane] = eligible;
    workgroupBarrier();
    for (var step = 1u; step < 256u; step <<= 1u) {
        var addend = 0u;
        if lane >= step { addend = prefix[lane - step]; }
        workgroupBarrier();
        prefix[lane] += addend;
        workgroupBarrier();
    }
    if eligible != 0u {
        let output_index = group_offsets[wid.x] + prefix[lane] - 1u;
        output_indices[output_index] = index;
    }
}
