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

fn tinted(color: vec3<f32>, gray: f32) -> vec3<f32> {
    if gray <= 0.0 || gray >= 1.0 { return vec3<f32>(gray); }
    let luma = vec3<f32>(0.3, 0.59, 0.11);
    let centered = color - dot(color, luma);
    let lo = min(centered.r, min(centered.g, centered.b));
    let hi = max(centered.r, max(centered.g, centered.b));
    let scale = min(1.0, min(gray / max(-lo, 1e-9), (1.0 - gray) / max(hi, 1e-9)));
    return gray + centered * scale;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0, input.a, input.a > 0.0);
    let alpha = input.a;
    var out = rgb;

    let high = max(rgb.r, max(rgb.g, rgb.b));
    let low = min(rgb.r, min(rgb.g, rgb.b));
    let sector = 6.0 * hue(rgb, high, high - low);
    let index = u32(floor(sector)) % 6u;
    let weight = 0.01 * mix(p(index), p((index + 1u) % 6u), fract(sector));
    let gray = max(0.0, low + (high - low) * weight);
    out = select(vec3<f32>(gray), tinted(vec3<f32>(p(7u), p(8u), p(9u)), gray), p(6u) == 1.0);
    if params.hdr == 0u {
        out = clamp(out, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(out * alpha, alpha));
}
