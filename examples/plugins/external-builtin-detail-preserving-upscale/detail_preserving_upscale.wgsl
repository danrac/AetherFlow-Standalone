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

fn tap(p: vec2<i32>, size: vec2<i32>) -> vec4<f32> {
    return textureLoad(source, clamp(p, vec2<i32>(0), size - 1), 0);
}

fn catmull_weights(t: f32) -> vec4<f32> {
    let t2 = t * t;
    let t3 = t2 * t;
    return vec4<f32>(-0.5*t + t2 - 0.5*t3, 1.0 - 2.5*t2 + 1.5*t3,
        0.5*t + 2.0*t2 - 1.5*t3, -0.5*t2 + 0.5*t3);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let p = vec2<i32>(gid.xy);
    let size = vec2<i32>(i32(params.width), i32(params.height));
    let scale = control(0u) * 0.01;
    if scale <= 1.0 {
        textureStore(destination, p, textureLoad(source, p, 0));
        return;
    }
    if params.stage_index < 2u {
        let step = select(vec2<i32>(0, 1), vec2<i32>(1, 0), params.stage_index == 0u);
        let center = textureLoad(source, p, 0);
        let strength = 0.25 * control(1u) * 0.01;
        let result = center + strength * (tap(p - step, size) + tap(p + step, size) - 2.0 * center);
        textureStore(destination, p, result);
        return;
    }
    let center = (vec2<f32>(size) - 1.0) * 0.5;
    let xy = center + (vec2<f32>(p) - center) / scale;
    let base = vec2<i32>(floor(xy));
    let f = fract(xy);
    let wx = catmull_weights(f.x);
    let wy = catmull_weights(f.y);
    var cubic = vec4<f32>(0.0);
    for (var j=0; j<4; j+=1) {
        var line = vec4<f32>(0.0);
        for (var i=0; i<4; i+=1) {
            line += wx[i] * tap(base + vec2<i32>(i-1, j-1), size);
        }
        cubic += wy[j] * line;
    }

    let a = tap(base, size);
    let b = tap(base + vec2<i32>(1, 0), size);
    let c = tap(base + vec2<i32>(0, 1), size);
    let d = tap(base + 1, size);
    let linear = mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
    let lo = min(min(a, b), min(c, d));
    let hi = max(max(a, b), max(c, d));
    // Restrict overshoot to the local range, so reconstruction does not
    // ring around hard alpha edges or invent luminance outside the source.
    let sharpen = control(2u) * 0.01;
    var reconstructed = clamp(cubic + (cubic - linear) * sharpen, lo, hi);
    let alpha = select(linear.a, clamp(cubic.a, lo.a, hi.a), control(3u) >= 0.5);
    reconstructed = vec4<f32>(reconstructed.rgb * alpha / max(reconstructed.a, 1e-6), alpha);
    if params.hdr == 0u {
        reconstructed = vec4<f32>(clamp(reconstructed.rgb, vec3<f32>(0.0), vec3<f32>(alpha)), alpha);
    }
    textureStore(destination, p, reconstructed);
}
