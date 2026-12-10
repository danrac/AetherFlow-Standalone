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
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let slope = vec3<f32>(control(0u),control(1u),control(2u));
    let offset = vec3<f32>(control(3u),control(4u),control(5u));
    let power = vec3<f32>(control(6u),control(7u),control(8u));
    let saturation = control(9u);
    let clipping = control(10u)>0.5;
    var sop = rgb*slope+offset;
    if clipping { sop=clamp(sop,vec3<f32>(0.0),vec3<f32>(1.0)); }
    let powered = min(pow(max(sop,vec3<f32>(0.0)),power),vec3<f32>(1e30));
    let corrected = select(sop,powered,sop>=vec3<f32>(0.0));
    let luma = dot(corrected,vec3<f32>(0.2126,0.7152,0.0722));
    var output = vec3<f32>(luma)+saturation*(corrected-luma);
    if clipping || params.hdr==0u { output=clamp(output,vec3<f32>(0.0),vec3<f32>(1.0)); }
    textureStore(destination,pixel,vec4<f32>(output*input.a,input.a));
}
