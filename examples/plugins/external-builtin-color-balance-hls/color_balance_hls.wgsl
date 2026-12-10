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

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0, input.a, input.a > 0.0);
    let alpha = input.a;
    var out = rgb;

    if any(vec3<f32>(p(0u), p(1u), p(2u)) != vec3<f32>(0.0)) {
        let high = max(rgb.r, max(rgb.g, rgb.b));
        let low = min(rgb.r, min(rgb.g, rgb.b));
        let delta = high - low;
        let l = (high + low) * 0.5;
        let s = clamp(delta / max(1e-9, 1.0-abs(2.0*l-1.0)), 0.0, 1.0);
        let dl = p(1u) * 0.01;
        let ds = p(2u) * 0.01;
        let light = clamp(l + dl * select(l, 1.0-l, dl >= 0.0), 0.0, 1.0);
        let sat = clamp(s + ds * select(s, 1.0-s, ds >= 0.0), 0.0, 1.0);
        let h = hue(rgb, high, delta) + p(0u) / 360.0;
        let chroma = (1.0-abs(2.0*light-1.0))*sat;
        let wave = clamp(abs(fract(vec3<f32>(h) + vec3<f32>(0.0, 2.0/3.0, 1.0/3.0))*6.0-3.0)-1.0,
            vec3<f32>(0.0), vec3<f32>(1.0));
        out = light + chroma * (wave - 0.5);
    }
    if params.hdr == 0u {
        out = clamp(out, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(out * alpha, alpha));
}
