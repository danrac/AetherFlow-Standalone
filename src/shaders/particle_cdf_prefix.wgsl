// Warm exact-CDF path for immutable typed particle thumbnails.
// Prefix construction preserves the legacy row-major f64 addition order.
// Selection then performs independent strict upper-bound searches.

struct Pair64 { lo: u32, hi: u32 }
struct Params { count: u32, query_count: u32, sample_bits: u32, _pad: u32 }

@group(0) @binding(0) var<storage, read> typed_alpha: array<u32>;
@group(0) @binding(1) var<storage, read> alpha8_weights: array<Pair64>;
@group(0) @binding(2) var<storage, read_write> prefix: array<Pair64>;
@group(0) @binding(3) var<storage, read_write> total: array<Pair64>;
@group(0) @binding(4) var<storage, read> thresholds: array<Pair64>;
@group(0) @binding(5) var<storage, read_write> selected: array<u32>;
@group(0) @binding(6) var<uniform> params: Params;

fn zero64() -> Pair64 { return Pair64(0u, 0u); }
fn is_zero64(v: Pair64) -> bool { return (v.lo | v.hi) == 0u; }
fn exponent(v: Pair64) -> u32 { return (v.hi >> 20u) & 2047u; }
fn significand(v: Pair64) -> Pair64 {
    return Pair64(v.lo, (v.hi & 1048575u) | 1048576u);
}

fn shift_right_jam(v: Pair64, shift: u32) -> Pair64 {
    if shift == 0u { return v; }
    var out = zero64();
    var lost = false;
    if shift < 32u {
        let mask = (1u << shift) - 1u;
        lost = (v.lo & mask) != 0u;
        out.lo = (v.lo >> shift) | (v.hi << (32u - shift));
        out.hi = v.hi >> shift;
    } else if shift == 32u {
        lost = v.lo != 0u;
        out.lo = v.hi;
    } else if shift < 64u {
        let s = shift - 32u;
        let mask = (1u << s) - 1u;
        lost = v.lo != 0u || (v.hi & mask) != 0u;
        out.lo = v.hi >> s;
    } else {
        lost = !is_zero64(v);
    }
    if lost { out.lo |= 1u; }
    return out;
}

fn add64_positive(left: Pair64, right: Pair64) -> Pair64 {
    if is_zero64(left) { return right; }
    if is_zero64(right) { return left; }
    var a = left;
    var b = right;
    var ea = exponent(a);
    var eb = exponent(b);
    if ea < eb || (ea == eb && (a.hi < b.hi || (a.hi == b.hi && a.lo < b.lo))) {
        let swap = a; a = b; b = swap;
        ea = exponent(a); eb = exponent(b);
    }
    let sa = significand(a);
    let sb = significand(b);
    let xa = Pair64(sa.lo << 3u, (sa.hi << 3u) | (sa.lo >> 29u));
    var xb = Pair64(sb.lo << 3u, (sb.hi << 3u) | (sb.lo >> 29u));
    xb = shift_right_jam(xb, ea - eb);
    let low = xa.lo + xb.lo;
    let carry = select(0u, 1u, low < xa.lo);
    var sum = Pair64(low, xa.hi + xb.hi + carry);
    var result_exp = ea;
    if (sum.hi & 16777216u) != 0u {
        sum = shift_right_jam(sum, 1u);
        result_exp += 1u;
    }
    var sig = Pair64((sum.lo >> 3u) | (sum.hi << 29u), sum.hi >> 3u);
    let round = sum.lo & 7u;
    if round > 4u || (round == 4u && (sig.lo & 1u) != 0u) {
        let rounded = sig.lo + 1u;
        sig.hi += select(0u, 1u, rounded == 0u);
        sig.lo = rounded;
    }
    if sig.hi >= 2097152u {
        sig = shift_right_jam(sig, 1u);
        result_exp += 1u;
    }
    return Pair64(sig.lo, (result_exp << 20u) | (sig.hi & 1048575u));
}

fn f64_from_f32(value: f32) -> Pair64 {
    let bits = bitcast<u32>(value);
    let sign = bits >> 31u;
    let exp = (bits >> 23u) & 255u;
    var frac = bits & 8388607u;
    if exp == 0u && frac == 0u { return zero64(); }
    var double_exp = 0u;
    if exp != 0u {
        double_exp = exp + 896u;
    } else {
        var highest = 0u;
        for (var bit = 0u; bit < 23u; bit += 1u) {
            if frac >= (1u << bit) { highest = bit; }
        }
        frac <<= 23u - highest;
        double_exp = highest + 874u;
    }
    frac &= 8388607u;
    return Pair64(frac << 29u, (sign << 31u) | (double_exp << 20u) | (frac >> 3u));
}

fn weight_at(index: u32) -> Pair64 {
    if params.sample_bits == 8u { return alpha8_weights[typed_alpha[index] & 255u]; }
    return f64_from_f32(bitcast<f32>(typed_alpha[index]));
}

fn pair_greater(a: Pair64, b: Pair64) -> bool {
    return (a.hi >> 31u) == 0u && (
        (a.hi > b.hi) || (a.hi == b.hi && a.lo > b.lo)
    );
}

@compute @workgroup_size(1)
fn build_exact_prefix(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x != 0u { return; }
    var cumulative = zero64();
    for (var index = 0u; index < params.count; index += 1u) {
        cumulative = add64_positive(cumulative, weight_at(index));
        prefix[index] = cumulative;
    }
    total[0] = cumulative;
}

@compute @workgroup_size(64)
fn select_parallel(@builtin(global_invocation_id) gid: vec3<u32>) {
    let query = gid.x;
    if query >= params.query_count { return; }
    let threshold = thresholds[query];
    var low = 0u;
    var high = params.count;
    while low < high {
        let mid = low + ((high - low) >> 1u);
        if pair_greater(prefix[mid], threshold) {
            high = mid;
        } else {
            low = mid + 1u;
        }
    }
    selected[query] = min(low, params.count - 1u);
}
