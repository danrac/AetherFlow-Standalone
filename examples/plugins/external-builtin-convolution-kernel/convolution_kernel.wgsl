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
    let hi = vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    var total = vec3<f32>(0.0);
    for (var i = 0u; i < 9u; i++) {
        let weight = control(i);
        if weight != 0.0 {
            let offset = vec2<i32>(i32(i%3u)-1,i32(i/3u)-1);
            let sample_color = textureLoad(source,clamp(pixel+offset,vec2<i32>(0),hi),0);
            total += weight*sample_color.rgb/select(1.0,sample_color.a,sample_color.a>0.0);
        }
    }
    let scaled = total*control(9u)+vec3<f32>(control(10u));
    let adjusted = max(vec3<f32>(0.0),select(scaled,abs(scaled),control(11u)>0.5));
    var output = mix(adjusted,rgb,control(12u)*0.01);
    if params.hdr == 0u {
        output = clamp(output, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
