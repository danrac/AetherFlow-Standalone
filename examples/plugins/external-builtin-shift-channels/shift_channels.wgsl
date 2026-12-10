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


fn hue(rgb: vec3<f32>, high: f32, delta: f32) -> f32 {
    if delta == 0.0 { return 0.0; }
    if high == rgb.r { return fract((rgb.g - rgb.b) / (6.0 * delta)); }
    if high == rgb.g { return ((rgb.b - rgb.r) / delta + 2.0) / 6.0; }
    return ((rgb.r - rgb.g) / delta + 4.0) / 6.0;
}

fn pick(id: u32, rgb: vec3<f32>, alpha: f32) -> f32 {
    let high = max(rgb.r, max(rgb.g, rgb.b));
    let low = min(rgb.r, min(rgb.g, rgb.b));
    let light = (high + low) * 0.5;
    switch id {
        case 0u: { return alpha; }
        case 1u: { return rgb.r; }
        case 2u: { return rgb.g; }
        case 3u: { return rgb.b; }
        case 4u: { return dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722)); }
        case 5u: { return hue(rgb, high, high - low); }
        case 6u: { return light; }
        case 7u: { return clamp((high - low) / max(1e-9, 1.0 - abs(2.0 * light - 1.0)), 0.0, 1.0); }
        case 8u: { return 1.0; }
        case 10u: { return 0.5; }
        default: { return 0.0; }
    }
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0, input.a, input.a > 0.0);
    var alpha = input.a;
    var out = rgb;

    alpha = clamp(pick(u32(p(0u)), rgb, input.a), 0.0, 1.0);
    out = vec3<f32>(pick(u32(p(1u)), rgb, input.a),
        pick(u32(p(2u)), rgb, input.a), pick(u32(p(3u)), rgb, input.a));
    if params.hdr == 0u {
        out = clamp(out, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(out * alpha, alpha));
}
