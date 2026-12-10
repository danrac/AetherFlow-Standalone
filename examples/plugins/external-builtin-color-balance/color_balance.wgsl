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


@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0, input.a, input.a > 0.0);
    let alpha = input.a;
    var out = rgb;

    let luma = vec3<f32>(0.2126, 0.7152, 0.0722);
    let level = clamp(dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722)), 0.0, 1.0);
    let shadow = max(0.0, 1.0 - 2.0 * level);
    let highlight = max(0.0, 2.0 * level - 1.0);
    let mid = 1.0 - shadow - highlight;
    let adjustment = (shadow * vec3<f32>(p(0u), p(1u), p(2u))
        + mid * vec3<f32>(p(3u), p(4u), p(5u))
        + highlight * vec3<f32>(p(6u), p(7u), p(8u))) * 0.005;
    out = max(vec3<f32>(0.0), rgb + adjustment);
    if p(9u) == 1.0 { out = max(vec3<f32>(0.0), out + dot(rgb - out, luma)); }
    if params.hdr == 0u {
        out = clamp(out, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(out * alpha, alpha));
}
