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


fn luminance(pixel: vec2<i32>) -> f32 {
    let last = vec2<i32>(i32(params.width)-1, i32(params.height)-1);
    let rgba = textureLoad(source, clamp(pixel, vec2<i32>(0), last), 0);
    return dot(rgba.rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0, input.a, input.a > 0.0);
    let alpha = input.a;
    var out = rgb;

    let tl = luminance(pixel + vec2<i32>(-1,-1));
    let t = luminance(pixel + vec2<i32>(0,-1));
    let tr = luminance(pixel + vec2<i32>(1,-1));
    let l = luminance(pixel + vec2<i32>(-1,0));
    let r = luminance(pixel + vec2<i32>(1,0));
    let bl = luminance(pixel + vec2<i32>(-1,1));
    let b = luminance(pixel + vec2<i32>(0,1));
    let br = luminance(pixel + vec2<i32>(1,1));
    let magnitude = min(1.0, length(vec2<f32>(tr + 2.0*r + br - tl - 2.0*l - bl,
        bl + 2.0*b + br - tl - 2.0*t - tr)));
    out = mix(vec3<f32>(select(1.0-magnitude, magnitude, p(0u)==1.0)), rgb, p(1u)*0.01);
    if params.hdr == 0u {
        out = clamp(out, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(out * alpha, alpha));
}
