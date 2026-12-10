// Source-only prototype: exact Q53 integer turbulence estimate plus an f32-bit
// interval certificate. This kernel is not wired into production or correction.
struct Params { words: array<vec4<u32>, 4>, };
struct U64 { lo: u32, hi: u32, };
struct U128 { words: vec4<u32>, };
struct Coord { bits: U64, ok: u32, };
struct Div15 { value: U64, ok: u32, };
struct ProbeRecord { words: array<vec4<u32>, 2>, };
struct CacheRowTable { rows: array<vec4<u32>, 4>, };
struct CacheValue { value: U64, ok: u32, };

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read_write> result_words: array<vec2<u32>>;
@group(0) @binding(2) var<storage, read> probe_inputs: array<ProbeRecord>;
@group(0) @binding(3) var<storage, read_write> probe_outputs: array<vec4<u32>>;
@group(0) @binding(4) var<storage, read_write> horizontal_words: array<vec2<u32>>;
@group(0) @binding(5) var<uniform> cache_row_table: CacheRowTable;
@group(0) @binding(6) var<storage, read_write> cache_fault_status: array<atomic<u32>>;

const Q53_CACHE_INVALID: u32 = 4u;

const Q53: U64 = U64(0u, 0x00200000u);
const Q53_3: U64 = U64(0u, 0x00600000u);
const DIV15_CEIL_2_67: U64 = U64(0x88888889u, 0x88888888u);
const HASH_C1: U64 = U64(0x7f4a7c15u, 0x9e3779b9u);
const HASH_C2: U64 = U64(0x1ce4e5b9u, 0xbf58476du);
const HASH_C3: U64 = U64(0x133111ebu, 0x94d049bbu);

fn u64_add(a: U64, b: U64) -> U64 {
    let lo = a.lo + b.lo;
    return U64(lo, a.hi + b.hi + select(0u, 1u, lo < a.lo));
}
fn u64_sub(a: U64, b: U64) -> U64 {
    let borrow = select(0u, 1u, a.lo < b.lo);
    return U64(a.lo - b.lo, a.hi - b.hi - borrow);
}
fn u64_neg(a: U64) -> U64 { return u64_add(U64(~a.lo, ~a.hi), U64(1u, 0u)); }
fn u64_shl(a: U64, n: u32) -> U64 {
    if n == 0u { return a; }
    if n < 32u { return U64(a.lo << n, (a.hi << n) | (a.lo >> (32u - n))); }
    if n < 64u { return U64(0u, a.lo << (n - 32u)); }
    return U64(0u, 0u);
}
fn u64_shr(a: U64, n: u32) -> U64 {
    if n == 0u { return a; }
    if n < 32u { return U64((a.lo >> n) | (a.hi << (32u - n)), a.hi >> n); }
    if n < 64u { return U64(a.hi >> (n - 32u), 0u); }
    return U64(0u, 0u);
}
fn u64_bit(a: U64, n: u32) -> u32 {
    if n < 32u { return (a.lo >> n) & 1u; }
    if n < 64u { return (a.hi >> (n - 32u)) & 1u; }
    return 0u;
}
fn u64_any_low(a: U64, n: u32) -> bool {
    if n == 0u { return false; }
    if n < 32u { return (a.lo & ((1u << n) - 1u)) != 0u; }
    if n == 32u { return a.lo != 0u; }
    if n < 64u { return a.lo != 0u || (a.hi & ((1u << (n - 32u)) - 1u)) != 0u; }
    return a.lo != 0u || a.hi != 0u;
}
fn u64_cmp(a: U64, b: U64) -> i32 {
    if a.hi < b.hi { return -1; } if a.hi > b.hi { return 1; }
    if a.lo < b.lo { return -1; } if a.lo > b.lo { return 1; }
    return 0;
}
fn u128_word(a: U128, i: u32) -> u32 {
    if i == 0u { return a.words.x; } if i == 1u { return a.words.y; }
    if i == 2u { return a.words.z; } if i == 3u { return a.words.w; }
    return 0u;
}
fn u128_set_word(a: ptr<function, U128>, i: u32, value: u32) {
    if i == 0u { (*a).words.x = value; } else if i == 1u { (*a).words.y = value; }
    else if i == 2u { (*a).words.z = value; } else { (*a).words.w = value; }
}
fn u128_add(a: U128, b: U128) -> U128 {
    var out = U128(vec4<u32>(0u)); var carry = 0u;
    for (var i = 0u; i < 4u; i = i + 1u) {
        let x = u128_word(a, i); let y = u128_word(b, i);
        let s = x + y; let c0 = select(0u, 1u, s < x);
        let t = s + carry; let c1 = select(0u, 1u, t < s);
        u128_set_word(&out, i, t); carry = c0 | c1;
    }
    return out;
}
fn u128_neg(a: U128) -> U128 {
    var out = U128(~a.words); var carry = 1u;
    for (var i = 0u; i < 4u; i = i + 1u) {
        let x = u128_word(out, i); let y = x + carry;
        u128_set_word(&out, i, y); carry = select(0u, 1u, y < x);
    }
    return out;
}
// Exact 32x32 -> 64 multiplication using four 16-bit partial products.
// t <= (2^16-1)^2 + (2^16-2) = 2^32-2^16-1.
// w1 <= 2^16-1 + (2^16-1)^2 = 2^32-2^16, and
// hi <= (2^16-1)^2 + 2*(2^16-2) = 2^32-3; every u32 sum is bounded.
fn u32_mul_full(a: u32, b: u32) -> U64 {
    let a0 = a & 0xffffu;
    let a1 = a >> 16u;
    let b0 = b & 0xffffu;
    let b1 = b >> 16u;
    let w0 = a0 * b0;
    let t = a1 * b0 + (w0 >> 16u);
    let w1 = (t & 0xffffu) + a0 * b1;
    let hi = a1 * b1 + (t >> 16u) + (w1 >> 16u);
    let lo = (w1 << 16u) | (w0 & 0xffffu);
    return U64(lo, hi);
}

fn u128_mul64(a: U64, b: U64) -> U128 {
    // A=a.lo+2^32*a.hi and B=b.lo+2^32*b.hi, so AB is
    // p00+2^32*(p01+p10)+2^64*p11. Each p is an exact u32x32->u64.
    let p00 = u32_mul_full(a.lo, b.lo);
    let p01 = u32_mul_full(a.lo, b.hi);
    let p10 = u32_mul_full(a.hi, b.lo);
    let p11 = u32_mul_full(a.hi, b.hi);

    let s10 = p00.hi + p01.lo;
    let c10 = select(0u, 1u, s10 < p00.hi);
    let s11 = s10 + p10.lo;
    let c11 = select(0u, 1u, s11 < s10);
    let carry1 = c10 + c11; // 0..2; the three summed words are < 3*2^32.

    let s20 = p01.hi + p10.hi;
    let c20 = select(0u, 1u, s20 < p01.hi);
    let s21 = s20 + p11.lo;
    let c21 = select(0u, 1u, s21 < s20);
    let s22 = s21 + carry1;
    let c22 = select(0u, 1u, s22 < s21);
    let carry2 = c20 + c21 + c22; // 0..2; four terms are < 3*2^32.

    // The full product is strictly less than 2^128, hence this sum cannot overflow.
    let word3 = p11.hi + carry2;
    return U128(vec4<u32>(p00.lo, s11, s22, word3));
}
// Only the low 64 bits are needed by the wrapping hash. Modulo 2^64,
// high×high vanishes; the two cross products contribute only their low u32.
fn u64_mul_low(a: U64, b: U64) -> U64 {
    let low = u32_mul_full(a.lo, b.lo);
    return U64(low.lo, low.hi + a.hi * b.lo + a.lo * b.hi);
}
fn u128_shr64(a: U128, n: u32) -> U64 {
    let wi = n / 32u; let bi = n % 32u;
    var lo = u128_word(a, wi) >> bi;
    var hi = u128_word(a, wi + 1u) >> bi;
    if bi != 0u { lo = lo | (u128_word(a, wi + 1u) << (32u - bi)); hi = hi | (u128_word(a, wi + 2u) << (32u - bi)); }
    return U64(lo, hi);
}
fn u128_bit(a: U128, n: u32) -> u32 { return (u128_word(a, n / 32u) >> (n % 32u)) & 1u; }
fn u128_any_low(a: U128, n: u32) -> bool {
    let full = n / 32u; let rem = n % 32u;
    for (var i = 0u; i < full; i = i + 1u) { if u128_word(a, i) != 0u { return true; } }
    if rem != 0u && (u128_word(a, full) & ((1u << rem) - 1u)) != 0u { return true; }
    return false;
}
fn round_u128_shift_even(a: U128, shift: u32) -> U64 {
    var q = u128_shr64(a, shift);
    let guard = u128_bit(a, shift - 1u) != 0u;
    let sticky = u128_any_low(a, shift - 1u);
    if guard && (sticky || (q.lo & 1u) != 0u) { q = u64_add(q, U64(1u, 0u)); }
    return q;
}
fn mul_q53(a: U64, b: U64) -> U64 { return round_u128_shift_even(u128_mul64(a, b), 53u); }
fn smooth_q53(frac: U64) -> U64 {
    let square = mul_q53(frac, frac);
    let complement = u64_sub(Q53_3, u64_shl(frac, 1u));
    return mul_q53(square, complement);
}
fn lerp_q53(a: U64, b: U64, t: U64) -> U64 {
    let left = mul_q53(a, u64_sub(Q53, t));
    let right = mul_q53(b, t);
    return u64_add(left, right);
}
fn div15_rne(n: U64) -> Div15 {
    // n <= 15*2^53 < 2^57. ceil(2^67/15) overestimates n/15 by <1/1024;
    // any nonzero remainder is at least 1/15, so this product yields floor(n/15).
    let product = u128_mul64(n, DIV15_CEIL_2_67);
    let q = u128_shr64(product, 67u);
    let fifteen_q = u64_sub(u64_shl(q, 4u), q);
    if u64_cmp(fifteen_q, n) > 0 { return Div15(q, 0u); }
    let rem = u64_sub(n, fifteen_q);
    if u64_cmp(rem, U64(15u, 0u)) >= 0 { return Div15(q, 0u); }
    if rem.lo >= 8u { return Div15(u64_add(q, U64(1u, 0u)), 1u); }
    return Div15(q, 1u);
}
fn sign_extended_i32(v: i32) -> U64 {
    return U64(bitcast<u32>(v), select(0u, 0xffffffffu, v < 0));
}
fn affine_intercept_shift18(v: U64) -> U128 {
    let sign = select(0u, 0xffffffffu, (v.hi & 0x80000000u) != 0u);
    return U128(vec4<u32>(v.lo << 18u, (v.hi << 18u) | (v.lo >> 14u),
        (sign << 18u) | (v.hi >> 14u), (sign << 18u) | (sign >> 14u)));
}
fn affine_q44(slope: U64, pixel: u32, intercept: U64) -> Coord {
    let product = u128_mul64(slope, U64(pixel, 0u));
    let raw = u128_add(product, affine_intercept_shift18(intercept));
    let negative = (raw.words.w & 0x80000000u) != 0u;
    var mag = raw;
    if negative { mag = u128_neg(raw); }
    var q = u128_shr64(mag, 18u);
    let guard = u128_bit(mag, 17u) != 0u;
    let sticky = u128_any_low(mag, 17u);
    if guard && (sticky || (q.lo & 1u) != 0u) { q = u64_add(q, U64(1u, 0u)); }
    // The admitted base coordinate is strictly less than 2^15 in Q44.
    if q.hi > 0x08000000u || (q.hi == 0x08000000u && q.lo == 0u) { return Coord(U64(0u, 0u), 0u); }
    if q.hi >= 0x08000000u { return Coord(U64(0u, 0u), 0u); }
    if negative { q = u64_neg(q); }
    return Coord(q, 1u);
}
fn coord_octave(q: U64, octave: u32) -> U64 { return u64_shl(q, octave); }
fn q44_fraction_q53(q: U64) -> U64 {
    return U64(q.lo << 9u, (q.lo >> 23u) | ((q.hi & 0xfffu) << 9u));
}
fn q44_floor(q: U64) -> i32 { return bitcast<i32>(q.hi) >> 12u; }
fn hash_word(ix: i32, iy: i32, seed: U64) -> U64 {
    let x = u64_mul_low(sign_extended_i32(ix), HASH_C1);
    let y = u64_mul_low(sign_extended_i32(iy), HASH_C2);
    var n = U64(x.lo ^ y.lo ^ seed.lo, x.hi ^ y.hi ^ seed.hi);
    n = u64_mul_low(U64(n.lo ^ u64_shr(n, 30u).lo, n.hi ^ u64_shr(n, 30u).hi), HASH_C2);
    n = u64_mul_low(U64(n.lo ^ u64_shr(n, 27u).lo, n.hi ^ u64_shr(n, 27u).hi), HASH_C3);
    n = U64(n.lo ^ u64_shr(n, 31u).lo, n.hi ^ u64_shr(n, 31u).hi);
    return u64_shr(n, 11u);
}
fn noise_q53(x: U64, y: U64, seed: U64) -> U64 {
    let ix = q44_floor(x); let iy = q44_floor(y);
    let fx = q44_fraction_q53(x); let fy = q44_fraction_q53(y);
    let sx = smooth_q53(fx); let sy = smooth_q53(fy);
    let h00 = hash_word(ix, iy, seed); let h10 = hash_word(ix + 1, iy, seed);
    let h01 = hash_word(ix, iy + 1, seed); let h11 = hash_word(ix + 1, iy + 1, seed);
    return lerp_q53(lerp_q53(h00, h10, sx), lerp_q53(h01, h11, sx), sy);
}
fn fractal_q53(x: U64, y: U64, seed: U64) -> Div15 {
    let n0 = noise_q53(x, y, seed);
    let n1 = noise_q53(coord_octave(x, 1u), coord_octave(y, 1u), u64_add(seed, U64(1u, 0u)));
    let n2 = noise_q53(coord_octave(x, 2u), coord_octave(y, 2u), u64_add(seed, U64(2u, 0u)));
    let n3 = noise_q53(coord_octave(x, 3u), coord_octave(y, 3u), u64_add(seed, U64(3u, 0u)));
    let a = u64_shl(n0, 3u); let b = u64_shl(n1, 2u);
    let c = u64_shl(n2, 1u);
    return div15_rne(u64_add(u64_add(a, b), u64_add(c, n3)));
}
fn horizontal_cache_value(pixel_x: u32, lattice_y: i32, octave: u32) -> CacheValue {
    if octave >= 4u || pixel_x >= params.words[0].x { return CacheValue(U64(0u, 0u), 0u); }
    let row = cache_row_table.rows[octave];
    let start = bitcast<i32>(row.x);
    if row.w != octave || lattice_y < start { return CacheValue(U64(0u, 0u), 0u); }
    let row_delta = u32(lattice_y - start);
    if row_delta >= row.y { return CacheValue(U64(0u, 0u), 0u); }
    let flat_row = row.z + row_delta;
    let index = flat_row * params.words[0].x + pixel_x;
    if index >= arrayLength(&horizontal_words) {
        return CacheValue(U64(0u, 0u), 0u);
    }
    let words = horizontal_words[index];
    return CacheValue(U64(words.x, words.y), 1u);
}
fn noise_q53_horizontal_cached(y: U64, pixel_x: u32, octave: u32) -> CacheValue {
    let iy = q44_floor(y);
    let sy = smooth_q53(q44_fraction_q53(y));
    let row0 = horizontal_cache_value(pixel_x, iy, octave);
    let row1 = horizontal_cache_value(pixel_x, iy + 1, octave);
    if row0.ok == 0u || row1.ok == 0u { return CacheValue(U64(0u, 0u), 0u); }
    return CacheValue(lerp_q53(row0.value, row1.value, sy), 1u);
}
fn fractal_q53_horizontal_cached(y: U64, pixel_x: u32) -> Div15 {
    let n0 = noise_q53_horizontal_cached(y, pixel_x, 0u);
    let n1 = noise_q53_horizontal_cached(coord_octave(y, 1u), pixel_x, 1u);
    let n2 = noise_q53_horizontal_cached(coord_octave(y, 2u), pixel_x, 2u);
    let n3 = noise_q53_horizontal_cached(coord_octave(y, 3u), pixel_x, 3u);
    if n0.ok == 0u || n1.ok == 0u || n2.ok == 0u || n3.ok == 0u { return Div15(U64(0u, 0u), 0u); }
    let a = u64_shl(n0.value, 3u); let b = u64_shl(n1.value, 2u);
    let c = u64_shl(n2.value, 1u);
    return div15_rne(u64_add(u64_add(a, b), u64_add(c, n3.value)));
}

fn highest_bit(a: U64) -> i32 {
    if a.hi != 0u { return 63 - i32(countLeadingZeros(a.hi)); }
    if a.lo != 0u { return 31 - i32(countLeadingZeros(a.lo)); }
    return -1;
}
fn round_u64_shift_even(a: U64, shift: u32) -> U64 {
    if shift == 0u { return a; }
    var q = u64_shr(a, shift);
    let guard = u64_bit(a, shift - 1u) != 0u;
    let sticky = u64_any_low(a, shift - 1u);
    if guard && (sticky || (q.lo & 1u) != 0u) { q = u64_add(q, U64(1u, 0u)); }
    return q;
}
fn q53_to_f32_bits(value: U64) -> u32 {
    if value.lo == 0u && value.hi == 0u { return 0u; }
    let top = highest_bit(value);
    var exponent = top - 53;
    var significand: U64;
    if top > 23 { significand = round_u64_shift_even(value, u32(top - 23)); }
    else { significand = u64_shl(value, u32(23 - top)); }
    if significand.lo >= 0x01000000u { significand = u64_shr(significand, 1u); exponent = exponent + 1; }
    if exponent < -126 { return 0u; } // nonzero Q53 inputs are always normal; defensive refusal sentinel.
    if exponent > 127 { return 0x7f800000u; }
    return (u32(exponent + 127) << 23u) | (significand.lo & 0x007fffffu);
}
fn emit(index: u32, bits: u32, flag: u32) {
    if index < arrayLength(&result_words) { result_words[index] = vec2<u32>(bits, flag); }
}
@compute @workgroup_size(64)
fn q53_arithmetic_probe(@builtin(global_invocation_id) gid: vec3<u32>) {
    let index = gid.x;
    if index >= arrayLength(&probe_inputs) || index >= arrayLength(&probe_outputs) { return; }
    let a = probe_inputs[index].words[0];
    let b = probe_inputs[index].words[1];
    var out = vec4<u32>(0u);
    switch a.x {
        case 0u: { let p = u128_mul64(U64(a.y, a.z), U64(a.w, b.x)); out = p.words; }
        case 1u: { let q = mul_q53(U64(a.y, a.z), U64(a.w, b.x)); out = vec4<u32>(q.lo, q.hi, 1u, 0u); }
        case 2u: { let q = div15_rne(U64(a.y, a.z)); out = vec4<u32>(q.value.lo, q.value.hi, q.ok, 0u); }
        case 3u: { let q = affine_q44(U64(a.y, a.z), a.w, U64(b.x, b.y)); out = vec4<u32>(q.bits.lo, q.bits.hi, q.ok, 0u); }
        case 4u: { let q = U64(a.y, a.z); let f = q44_fraction_q53(q); out = vec4<u32>(bitcast<u32>(q44_floor(q)), f.lo, f.hi, 1u); }
        case 5u: { let q = hash_word(bitcast<i32>(a.y), bitcast<i32>(a.z), U64(a.w, b.x)); out = vec4<u32>(q.lo, q.hi, 1u, 0u); }
        case 6u: { let q = q53_to_f32_bits(U64(a.y, a.z)); out = vec4<u32>(q, 1u, 0u, 0u); }
        case 7u: { let q = u64_mul_low(U64(a.y, a.z), U64(a.w, b.x)); out = vec4<u32>(q.lo, q.hi, 1u, 0u); }
        default: { out = vec4<u32>(0u, 0u, 0u, 2u); }
    }
    probe_outputs[index] = out;
}

@compute @workgroup_size(64)
fn turbulence_q53_certify(@builtin(global_invocation_id) gid: vec3<u32>) {
    let width = params.words[0].x; let height = params.words[0].y;
    let radius = U64(params.words[0].z, params.words[0].w);
    if width == 0u || height == 0u || width > 8192u || height > 8192u {
        if gid.x == 0u && gid.y == 0u { emit(0u, 0u, 2u); }
        return;
    }
    if gid.x >= width || gid.y >= height { return; }
    let index = gid.y * width + gid.x;
    if radius.hi >= Q53.hi {
        emit(index, 0u, 2u); return;
    }
    let x_pixel = gid.x; let y_pixel = gid.y;
    let seed = U64(params.words[1].x, params.words[1].y);
    let slope_x = U64(params.words[1].z, params.words[1].w);
    let slope_y = U64(params.words[2].x, params.words[2].y);
    let intercept_x = U64(params.words[2].z, params.words[2].w);
    let intercept_y = U64(params.words[3].x, params.words[3].y);
    let max_slope = U64(0u, 0x20000000u); // 0.5 in Q62.
    let max_intercept = U64(0u, 0x08000000u); // 2^15 in Q44.
    var abs_ix = intercept_x;
    var abs_iy = intercept_y;
    if (intercept_x.hi & 0x80000000u) != 0u { abs_ix = u64_neg(intercept_x); }
    if (intercept_y.hi & 0x80000000u) != 0u { abs_iy = u64_neg(intercept_y); }
    if (slope_x.lo == 0u && slope_x.hi == 0u) || u64_cmp(slope_x, max_slope) > 0 ||
       (slope_y.lo == 0u && slope_y.hi == 0u) || u64_cmp(slope_y, max_slope) > 0 ||
       (slope_x.hi & 0x80000000u) != 0u || (slope_y.hi & 0x80000000u) != 0u ||
       u64_cmp(abs_ix, max_intercept) >= 0 || u64_cmp(abs_iy, max_intercept) >= 0 {
        emit(index, 0u, 2u); return;
    }
    let x = affine_q44(slope_x, x_pixel, intercept_x);
    let y = affine_q44(slope_y, y_pixel, intercept_y);
    if x.ok == 0u || y.ok == 0u { emit(index, 0u, 2u); return; }
    let estimate = fractal_q53(x.bits, y.bits, seed);
    if estimate.ok == 0u || u64_cmp(estimate.value, radius) < 0 {
        emit(index, 0u, 0u); return;
    }
    let low = u64_sub(estimate.value, radius);
    let high = u64_add(estimate.value, radius);
    let low_bits = q53_to_f32_bits(low);
    let high_bits = q53_to_f32_bits(high);
    if low_bits == high_bits { emit(index, low_bits, 1u); }
    else { emit(index, 0u, 0u); }
}

@compute @workgroup_size(64)
fn turbulence_q53_certify_horizontal(@builtin(global_invocation_id) gid: vec3<u32>) {
    let width = params.words[0].x; let height = params.words[0].y;
    let radius = U64(params.words[0].z, params.words[0].w);
    if width == 0u || height == 0u || width > 8192u || height > 8192u {
        if gid.x == 0u && gid.y == 0u { emit(0u, 0u, 2u); }
        return;
    }
    if gid.x >= width || gid.y >= height { return; }
    let index = gid.y * width + gid.x;
    if radius.hi >= Q53.hi {
        emit(index, 0u, 2u); return;
    }
    let x_pixel = gid.x; let y_pixel = gid.y;
    let slope_x = U64(params.words[1].z, params.words[1].w);
    let slope_y = U64(params.words[2].x, params.words[2].y);
    let intercept_x = U64(params.words[2].z, params.words[2].w);
    let intercept_y = U64(params.words[3].x, params.words[3].y);
    let max_slope = U64(0u, 0x20000000u); // 0.5 in Q62.
    let max_intercept = U64(0u, 0x08000000u); // 2^15 in Q44.
    var abs_ix = intercept_x;
    var abs_iy = intercept_y;
    if (intercept_x.hi & 0x80000000u) != 0u { abs_ix = u64_neg(intercept_x); }
    if (intercept_y.hi & 0x80000000u) != 0u { abs_iy = u64_neg(intercept_y); }
    if (slope_x.lo == 0u && slope_x.hi == 0u) || u64_cmp(slope_x, max_slope) > 0 ||
       (slope_y.lo == 0u && slope_y.hi == 0u) || u64_cmp(slope_y, max_slope) > 0 ||
       (slope_x.hi & 0x80000000u) != 0u || (slope_y.hi & 0x80000000u) != 0u ||
       u64_cmp(abs_ix, max_intercept) >= 0 || u64_cmp(abs_iy, max_intercept) >= 0 {
        emit(index, 0u, 2u); return;
    }
    let x = affine_q44(slope_x, x_pixel, intercept_x);
    let y = affine_q44(slope_y, y_pixel, intercept_y);
    if x.ok == 0u || y.ok == 0u { emit(index, 0u, 2u); return; }
    let estimate = fractal_q53_horizontal_cached(y.bits, x_pixel);
    if estimate.ok == 0u {
        atomicOr(&cache_fault_status[0], Q53_CACHE_INVALID);
        emit(index, 0u, 2u); return;
    }
    if u64_cmp(estimate.value, radius) < 0 {
        emit(index, 0u, 0u); return;
    }
    let low = u64_sub(estimate.value, radius);
    let high = u64_add(estimate.value, radius);
    let low_bits = q53_to_f32_bits(low);
    let high_bits = q53_to_f32_bits(high);
    if low_bits == high_bits { emit(index, low_bits, 1u); }
    else { emit(index, 0u, 0u); }
}

@compute @workgroup_size(64)
fn q53_horizontal_cache_build(@builtin(global_invocation_id) gid: vec3<u32>) {
    let index = gid.x;
    if index >= arrayLength(&horizontal_words) { return; }
    let width = params.words[0].x;
    if width == 0u || width > 8192u || params.words[0].y == 0u || params.words[0].y > 8192u {
        atomicOr(&cache_fault_status[0], Q53_CACHE_INVALID);
        return;
    }
    let flat_row = index / width;
    let pixel_x = index % width;
    var found = false;
    var octave = 0u;
    var lattice_y = 0i;
    for (var candidate = 0u; candidate < 4u; candidate = candidate + 1u) {
        let row = cache_row_table.rows[candidate];
        if row.w != candidate { continue; }
        if flat_row >= row.z && flat_row - row.z < row.y {
            octave = candidate;
            lattice_y = bitcast<i32>(row.x) + i32(flat_row - row.z);
            found = true;
            break;
        }
    }
    if !found {
        atomicOr(&cache_fault_status[0], Q53_CACHE_INVALID);
        return;
    }
    let seed = U64(params.words[1].x, params.words[1].y);
    let slope_x = U64(params.words[1].z, params.words[1].w);
    let intercept_x = U64(params.words[2].z, params.words[2].w);
    let x = affine_q44(slope_x, pixel_x, intercept_x);
    if x.ok == 0u {
        atomicOr(&cache_fault_status[0], Q53_CACHE_INVALID);
        return;
    }
    let octave_x = coord_octave(x.bits, octave);
    let ix = q44_floor(octave_x);
    let sx = smooth_q53(q44_fraction_q53(octave_x));
    let octave_seed = u64_add(seed, U64(octave, 0u));
    let horizontal = lerp_q53(
        hash_word(ix, lattice_y, octave_seed),
        hash_word(ix + 1, lattice_y, octave_seed),
        sx,
    );
    horizontal_words[index] = vec2<u32>(horizontal.lo, horizontal.hi);
}
