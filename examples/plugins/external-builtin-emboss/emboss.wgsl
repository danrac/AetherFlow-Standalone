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


fn sample_luma(position: vec2<f32>) -> f32 {
    let base = vec2<i32>(floor(position));
    let f = fract(position);
    let last = vec2<i32>(i32(params.width)-1, i32(params.height)-1);
    let zero = vec2<i32>(0);
    let a = textureLoad(source, clamp(base, zero, last), 0).rgb;
    let b = textureLoad(source, clamp(base+vec2<i32>(1,0), zero, last), 0).rgb;
    let c = textureLoad(source, clamp(base+vec2<i32>(0,1), zero, last), 0).rgb;
    let d = textureLoad(source, clamp(base+vec2<i32>(1,1), zero, last), 0).rgb;
    return dot(mix(mix(a,b,f.x), mix(c,d,f.x), f.y), vec3<f32>(0.2126,0.7152,0.0722));
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0, input.a, input.a > 0.0);
    let alpha = input.a;
    var out = rgb;

    let angle = radians(p(0u));
    let d = vec2<f32>(cos(angle),-sin(angle))*p(1u);
    let pos = vec2<f32>(gid.xy);
    let gray = clamp(0.5 + (sample_luma(pos+d)-sample_luma(pos-d))*p(2u)*0.01, 0.0, 1.0);
    out = mix(vec3<f32>(gray), rgb, p(3u)*0.01);
    if params.hdr == 0u {
        out = clamp(out, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(out * alpha, alpha));
}
