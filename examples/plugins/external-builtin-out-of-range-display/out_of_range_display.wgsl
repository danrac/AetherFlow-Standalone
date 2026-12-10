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
    let channels=array<f32,6>(max(rgb.r,max(rgb.g,rgb.b)),rgb.r,rgb.g,rgb.b,input.a,
        dot(rgb,vec3<f32>(0.2126,0.7152,0.0722)));
    let value=channels[u32(control(0u))];
    let highlight=vec3<f32>(control(1u),control(2u),control(3u));
    let output=select(select(vec3<f32>(value*0.35),1.0-highlight,value<0.0),highlight,value>1.0);
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
