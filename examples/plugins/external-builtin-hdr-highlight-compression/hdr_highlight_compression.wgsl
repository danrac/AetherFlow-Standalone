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

fn signed_pow(color: vec3<f32>, exponent: f32) -> vec3<f32> {
    return sign(color)*pow(abs(color),vec3<f32>(exponent));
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
    let strength=control(0u)*0.01;
    if strength==0.0 { textureStore(destination,pixel,input); return; }
    let luma=max(0.0,dot(rgb,vec3<f32>(0.30,0.59,0.11)));
    let compressed=min(vec3<f32>(1.0),rgb/(1.0+luma));
    let output=signed_pow(mix(signed_pow(rgb,0.4),signed_pow(compressed,0.4),strength),2.5);
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
