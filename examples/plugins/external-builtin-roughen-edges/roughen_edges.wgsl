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
};

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn control(index: u32) -> f32 {
    return params.values[index / 4u][index % 4u];
}

fn hash(cell: vec3<i32>, seed: u32) -> f32 {
    let bits = bitcast<vec3<u32>>(cell);
    var value = bits.x * 374761393u + bits.y * 668265263u + bits.z * 1446648777u + seed * 1274126177u;
    value = (value ^ (value >> 13u)) * 1274126177u;
    return f32((value ^ (value >> 16u)) & 65535u) / 65535.0;
}

fn noise(point: vec3<f32>, seed: u32) -> f32 {
    let cell = vec3<i32>(floor(point));
    let f = fract(point);
    let w = f * f * (3.0 - 2.0 * f);
    let first = mix(
        mix(hash(cell, seed), hash(cell + vec3<i32>(1, 0, 0), seed), w.x),
        mix(hash(cell + vec3<i32>(0, 1, 0), seed), hash(cell + vec3<i32>(1, 1, 0), seed), w.x), w.y);
    let next = cell + vec3<i32>(0, 0, 1);
    let second = mix(
        mix(hash(next, seed), hash(next + vec3<i32>(1, 0, 0), seed), w.x),
        mix(hash(next + vec3<i32>(0, 1, 0), seed), hash(next + vec3<i32>(1, 1, 0), seed), w.x), w.y);
    return mix(first, second, w.z);
}

fn alpha_at(position: vec2<i32>) -> f32 {
    let extent = vec2<i32>(i32(params.width), i32(params.height));
    if any(position < vec2<i32>(0)) || any(position >= extent) { return 0.0; }
    return textureLoad(source, position, 0).a;
}

fn sample_alpha(position: vec2<f32>) -> f32 {
    let lo = vec2<i32>(floor(position));
    let f = fract(position);
    return mix(mix(alpha_at(lo), alpha_at(lo + vec2<i32>(1, 0)), f.x),
               mix(alpha_at(lo + vec2<i32>(0, 1)), alpha_at(lo + vec2<i32>(1, 1)), f.x), f.y);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let border = control(0u);
    if input.a <= 0.0 || border <= 0.0 {
        textureStore(destination, pixel, input);
        return;
    }
    let center = vec2<f32>(gid.xy);
    let a = vec2<f32>(control(32u), control(33u));
    let b = vec2<f32>(control(34u), control(35u));
    let local = mat2x2<f32>(a, b) * center + vec2<f32>(control(36u), control(37u));
    let det = a.x * b.y - a.y * b.x;
    if abs(det) <= 0.00000001 {
        textureStore(destination, pixel, input);
        return;
    }
    let from_local = mat2x2<f32>(vec2<f32>(b.y, -a.y), vec2<f32>(-b.x, a.x)) * (1.0 / det);
    // Reject fully opaque interiors early using the longest radius.
    let directions = array<vec2<f32>, 8>(
        vec2<f32>(1.0, 0.0), vec2<f32>(-1.0, 0.0), vec2<f32>(0.0, 1.0), vec2<f32>(0.0, -1.0),
        vec2<f32>(0.7071, 0.7071), vec2<f32>(-0.7071, 0.7071), vec2<f32>(0.7071, -0.7071), vec2<f32>(-0.7071, -0.7071));
    var edge = input.a < 0.99999;
    for (var i = 0u; i < 8u && !edge; i++) {
        edge = sample_alpha(center + from_local * (directions[i] * border)) < 0.99999;
    }
    if !edge {
        textureStore(destination, pixel, input);
        return;
    }

    let scale = control(1u) * vec2<f32>(control(4u), 1.0);
    var point = vec3<f32>((local + vec2<f32>(control(5u), control(6u))) / scale, control(8u));
    var frequency_weight = 0.5;
    var sum = 0.0;
    var weight = 0.0;
    for (var octave = 0u; octave < u32(control(7u)); octave++) {
        sum += noise(point, u32(control(9u))) * frequency_weight;
        weight += frequency_weight;
        point *= 2.0;
        frequency_weight *= 0.5;
    }
    let radius = border * mix(1.0, sum / max(weight, 0.5), control(3u));
    var matte = input.a;
    for (var i = 0u; i < 8u; i++) {
        matte = min(matte, sample_alpha(center + from_local * (directions[i] * radius)));
    }
    let relative = clamp(matte / input.a, 0.0, 1.0);
    let adjusted = clamp((relative - 0.5) * control(2u) + 0.5, 0.0, 1.0);
    textureStore(destination, pixel, input * adjusted);
}
