struct Params {
    width: u32,
    height: u32,
    hdr: u32,
    parameter_count: u32,
    time_seconds: f32,
    stage_index: u32,
    pad0: u32,
    pad1: u32,
    values: array<vec4<f32>, 64>,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn p(index: u32) -> f32 {
    return params.values[index / 4u][index % 4u];
}

fn rotate(point: vec2<f32>, angle: f32) -> vec2<f32> {
    let c = cos(angle);
    let s = sin(angle);
    return vec2<f32>(c * point.x + s * point.y, c * point.y - s * point.x);
}

fn hash(cell: vec3<i32>, seed: u32) -> f32 {
    let xyz = bitcast<vec3<u32>>(cell);
    var h = seed ^ (xyz.x * 0x9e3779b1u) ^ (xyz.y * 0x85ebca77u) ^ (xyz.z * 0xc2b2ae3du);
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    return f32((h ^ (h >> 16u)) >> 8u) * (1.0 / 16777216.0);
}

fn spline_weights(f: f32) -> vec4<f32> {
    let squared = f * f;
    let cubed = squared * f;
    return 0.5 * vec4<f32>(
        -f + 2.0 * squared - cubed,
        2.0 - 5.0 * squared + 3.0 * cubed,
        f + 4.0 * squared - 3.0 * cubed,
        -squared + cubed);
}

fn soft_weights(f: f32) -> vec4<f32> {
    let r = 1.0 - f;
    return vec4<f32>(0.5 * r * r, 0.5 + r * f, 0.5 * f * f, 0.0);
}

fn noise(point: vec2<f32>, evolution: f32, seed: u32, basis: u32) -> f32 {
    // Bound integer conversion and leave headroom for neighbor taps.
    let xy = clamp(point, vec2<f32>(-10000000.0), vec2<f32>(10000000.0));
    let q = xy + vec2<f32>(select(0.0, 0.5, basis == 2u));
    let cell = vec3<i32>(vec2<i32>(floor(q)), i32(floor(evolution)));
    let z = fract(evolution);
    if basis == 0u {
        return mix(hash(cell, seed), hash(cell + vec3<i32>(0, 0, 1), seed), z);
    }
    let f = fract(q);
    var dx = vec4<f32>(1.0 - f.x, f.x, 0.0, 0.0);
    var dy = vec4<f32>(1.0 - f.y, f.y, 0.0, 0.0);
    var count = 2;
    var start = 0;
    if basis == 2u {
        dx = soft_weights(f.x);
        dy = soft_weights(f.y);
        count = 3;
        start = -1;
    } else if basis == 3u {
        dx = spline_weights(f.x);
        dy = spline_weights(f.y);
        count = 4;
        start = -1;
    }
    var result = 0.0;
    for (var y = 0; y < count; y += 1) {
        for (var x = 0; x < count; x += 1) {
            let corner = cell + vec3<i32>(start + x, start + y, 0);
            result += dx[x] * dy[y] * mix(
                hash(corner, seed), hash(corner + vec3<i32>(0, 0, 1), seed), z);
        }
    }
    return select(result, 0.5 + (result - 0.5) * 1.4246753, basis == 2u);
}

fn sample_octave(uv: vec2<f32>, evolution: f32, cycle: f32, z: f32, seed: u32, basis: u32) -> f32 {
    let a = noise(uv, evolution + z, seed, basis);
    if cycle == 0.0 {
        return a;
    }
    return mix(a, noise(uv, evolution - cycle + z, seed, basis), evolution / cycle);
}

fn shape(value: f32, kind: u32) -> f32 {
    let centered = 2.0 * value - 1.0;
    let ridge = max(0.0, 1.0 - abs(centered));
    switch kind {
        case 1u: { return max(0.0, 1.0 - centered * centered); }
        case 2u: { return ridge; }
        case 3u: { return ridge * ridge; }
        case 8u: {
            let narrow = min(1.0, abs(centered) / 0.12);
            return 1.0 - narrow * narrow;
        }
        default: { return value; }
    }
}

fn fractal(local: vec2<f32>, extent: vec2<f32>) -> f32 {
    let kind = u32(p(0u));
    let basis = u32(p(1u));
    let center = extent * 0.5;
    let offset = vec2<f32>(p(11u), p(12u));
    let sub_offset = vec2<f32>(p(18u), p(19u));
    let scales = select(vec2<f32>(p(9u), p(10u)), vec2<f32>(p(8u)), p(7u) == 1.0);
    let cell = max(vec2<f32>(1.0), scales * (2.0 / 3.0));
    let rotation = radians(p(6u));
    let sub_rotation = radians(p(17u));
    let complexity = p(14u);
    let influence = p(15u) * 0.01;
    let sub_scale = p(16u) * 0.01;
    let cycle = select(0.0, p(23u), p(22u) == 1.0);
    var evolution = p(21u) / 360.0;
    if cycle != 0.0 {
        evolution -= floor(evolution / cycle) * cycle;
    }
    let seed = u32(p(24u));
    var weighted = 0.0;
    var total = 0.0;
    var peak = 0.0;
    var depth = 1.0;
    var amplitude = 1.0;
    for (var i = 0u; i < 20u && f32(i) < complexity && amplitude > 0.0; i += 1u) {
        let index = f32(i);
        let origin = center + offset * select(1.0, depth, p(13u) == 1.0)
            + sub_offset * select(index, 0.0, p(20u) == 1.0);
        var uv = rotate(rotate(local - origin, rotation) / cell, index * sub_rotation) / depth;
        let z = index * 7.31;
        if kind >= 4u && kind <= 6u {
            let a = sample_octave(uv * 0.5, evolution, cycle, z + 3.1, (seed + i) ^ 85u, basis) - 0.5;
            if kind == 5u {
                uv = rotate(uv, -3.0 * a);
            } else {
                let b = sample_octave(uv * 0.5, evolution, cycle, z + 5.7, (seed + i) ^ 170u, basis) - 0.5;
                uv += vec2<f32>(a, b) * 1.5 * select(1.0, 0.5 + index * 0.35, kind == 6u);
            }
        }
        let value = shape(sample_octave(uv, evolution, cycle, z, seed + i, basis), kind);
        let weight = amplitude * min(1.0, complexity - index);
        weighted += weight * value;
        total += weight;
        peak = max(peak, weight * value);
        depth = clamp(depth * sub_scale, 1e-10, 1e10);
        amplitude *= influence;
    }
    return select(weighted / max(total, 1e-6), peak, kind == 7u);
}

fn tone(gray: f32) -> f32 {
    let value = (gray - 0.5) * p(3u) * 0.01 + 0.5 + p(4u) * 0.01;
    var mapped = value;
    switch u32(p(5u)) {
        case 0u: { mapped = clamp(value, 0.0, 1.0); }
        case 1u: { mapped = clamp(0.5 + 0.5 * tanh(2.0 * (value - 0.5)) / tanh(1.0), 0.0, 1.0); }
        case 2u: { mapped = 1.0 - abs(2.0 * fract(value * 0.5) - 1.0); }
        default: {}
    }
    return select(mapped, 1.0 - mapped, p(2u) == 1.0);
}

fn blend(base: vec3<f32>, gray: f32, mode: u32) -> vec3<f32> {
    let value = vec3<f32>(gray);
    switch mode {
        case 2u: { return base + value; }
        case 3u: { return base * value; }
        case 4u: { return 1.0 - (1.0 - base) * (1.0 - value); }
        case 5u: { return select(2.0 * base * value, 1.0 - 2.0 * (1.0 - base) * (1.0 - value), base > vec3<f32>(0.5)); }
        case 6u: { return abs(base - value); }
        default: { return value; }
    }
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height {
        return;
    }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let mode = u32(p(26u));
    if input.a <= 0.0 || (mode != 0u && p(25u) == 0.0) || p(27u) == 100.0 {
        textureStore(destination, pixel, input);
        return;
    }
    let column_x = vec2<f32>(p(32u), p(33u));
    let column_y = vec2<f32>(p(34u), p(35u));
    let local = mat2x2<f32>(column_x, column_y) * vec2<f32>(gid.xy)
        + vec2<f32>(p(36u), p(37u)) + vec2<f32>(0.5);
    let gray = tone(fractal(local, vec2<f32>(p(38u), p(39u))));
    let opacity = p(25u) * 0.01;
    let original = p(27u) * 0.01;
    let applied = blend(input.rgb / input.a, gray, mode) * input.a;
    var result = mix(input, vec4<f32>(applied, input.a), opacity * (1.0 - original));
    if mode == 0u {
        result = mix(vec4<f32>(applied, input.a) * opacity, input, original);
    }
    if params.hdr == 0u {
        result = vec4<f32>(clamp(result.rgb, vec3<f32>(0.0), vec3<f32>(result.a)), result.a);
    }
    textureStore(destination, pixel, result);
}
