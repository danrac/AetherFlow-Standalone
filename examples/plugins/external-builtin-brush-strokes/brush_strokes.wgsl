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

fn tap(p: vec2<i32>) -> vec4<f32> {
    let limit = vec2<i32>(i32(params.width), i32(params.height)) - 1;
    return textureLoad(source, clamp(p, vec2<i32>(0), limit), 0);
}

fn straight(value: vec4<f32>) -> vec3<f32> {
    return value.rgb / select(1.0, value.a, value.a > 0.0);
}

fn luma(rgb: vec3<f32>) -> f32 {
    return dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn noise(seed: u32) -> f32 {
    var bits = seed;
    bits = (bits ^ (bits >> 16u)) * 0x7feb352du;
    bits = (bits ^ (bits >> 15u)) * 0x846ca68bu;
    return f32((bits ^ (bits >> 16u)) >> 8u) / 16777216.0;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let original = textureLoad(source, pixel, 0);
    let density = control(3u);
    let surface = u32(control(5u));
    let blend = control(6u) * 0.01;
    if blend >= 1.0 || (surface == 0u && density == 0.0) {
        textureStore(destination, pixel, original);
        return;
    }
    var base = original;
    if surface == 1u { base = vec4<f32>(0.0); }
    if surface == 2u { base = vec4<f32>(1.0); }
    if surface == 3u { base = vec4<f32>(0.0, 0.0, 0.0, 1.0); }
    let brush = max(0.5, control(1u));
    let cell = vec2<u32>(floor(vec2<f32>(pixel) / max(1.0, brush * 2.0)));
    let seed = cell.x * 0x9e3779b9u ^ cell.y * 0x85ebca6bu ^ u32(control(7u));
    let coverage = clamp(density - noise(seed ^ 0x2c1b3c6du), 0.0, 1.0);
    let randomness = control(4u);
    let angle = radians(control(0u) + 60.0 * randomness * (noise(seed) - 0.5));
    let direction = vec2<f32>(sin(angle), -cos(angle));
    let length = control(2u) * mix(1.0, 0.5 + noise(seed ^ 0x297a2d39u), randomness * 0.5);
    let count = u32(clamp(ceil(length), 1.0, 12.0));
    let across = vec2<f32>(-direction.y, direction.x);
    let origin = vec2<f32>(pixel) + across * brush * randomness * (noise(seed ^ 0xbadc0ffeu) - 0.5);
    var paint = vec4<f32>(0.0);
    if coverage > 0.0 {
        for (var i = 0u; i < count; i++) {
            let position = (f32(i) + 0.5) / f32(count) - 0.5;
            paint += tap(vec2<i32>(round(origin + direction * position * length)));
        }
        paint *= coverage / f32(count);
    }
    var painted = base * (1.0 - coverage) + paint;
    if surface >= 2u { painted = paint + base * (1.0 - paint.a); }
    textureStore(destination, pixel, mix(painted, original, blend));
}
