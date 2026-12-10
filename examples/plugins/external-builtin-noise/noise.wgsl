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


fn sample_noise(pixel: vec2<u32>, salt: u32) -> f32 {
    let time = bitcast<u32>(params.time_seconds);
    var value = (pixel.x*0x9e3779b1u) ^ (pixel.y*0x85ebca77u) ^ time ^ salt;
    value = (value ^ (value >> 16u)) * 0x7feb352du;
    value = (value ^ (value >> 15u)) * 0x846ca68bu;
    return f32((value ^ (value >> 16u)) >> 8u) / 16777216.0 - 0.5;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0, input.a, input.a > 0.0);
    let alpha = input.a;
    var out = rgb;

    if p(0u) > 0.0 && input.a > 0.0 {
        let a = sample_noise(gid.xy, 0u);
        var variation = vec3<f32>(a);
        if p(1u) == 1.0 {
            variation = vec3<f32>(a, sample_noise(gid.xy, 0xc2b2ae3du), sample_noise(gid.xy, 0x27d4eb2fu));
        }
        let noisy = rgb + variation * p(0u) * 0.01;
        out = select(fract(noisy), clamp(noisy, vec3<f32>(0.0), vec3<f32>(1.0)), p(2u) == 1.0);
    }
    if params.hdr == 0u {
        out = clamp(out, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(out * alpha, alpha));
}
