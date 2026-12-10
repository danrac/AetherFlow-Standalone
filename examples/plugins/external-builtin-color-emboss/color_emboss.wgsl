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

fn straight_sample(position: vec2<f32>) -> vec3<f32> {
    let origin = vec2<i32>(floor(position));
    let frac = fract(position);
    let min_pos = vec2<i32>(0);
    let max_pos = vec2<i32>(i32(params.width)-1, i32(params.height)-1);
    let top_left = textureLoad(source, clamp(origin, min_pos, max_pos), 0);
    let top_right = textureLoad(source, clamp(origin+vec2<i32>(1,0), min_pos, max_pos), 0);
    let bottom_left = textureLoad(source, clamp(origin+vec2<i32>(0,1), min_pos, max_pos), 0);
    let bottom_right = textureLoad(source, clamp(origin+vec2<i32>(1,1), min_pos, max_pos), 0);
    let value = mix(mix(top_left, top_right, frac.x), mix(bottom_left, bottom_right, frac.x), frac.y);
    return value.rgb / select(1.0, value.a, value.a > 0.0);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    if input.a <= 0.0 {
        textureStore(destination, pixel, vec4<f32>(0.0));
        return;
    }
    let rgb = input.rgb / input.a;
    let angle = radians(control(0u));
    let shift = vec2<f32>(cos(angle), -sin(angle))*control(1u);
    let center = vec2<f32>(gid.xy);
    let edge = (straight_sample(center+shift) - straight_sample(center-shift))*control(2u)*0.01;
    var output = mix(max(vec3<f32>(0.0), rgb+edge), rgb, control(3u)*0.01);
    if params.hdr == 0u {
        output = clamp(output, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
