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

fn unit_hash(value: u32) -> f32 {
    var bits = value;
    bits = (bits ^ (bits >> 16u)) * 0x7feb352du;
    bits = (bits ^ (bits >> 15u)) * 0x846ca68bu;
    return f32((bits ^ (bits >> 16u)) >> 8u) / 16777216.0;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let seed = u32(control(3u));
    let animated = select(0u, bitcast<u32>(floor(params.time_seconds*1000.0)), control(2u)>0.5);
    let hash_input = gid.x * 0x9e3779b9u ^ gid.y * 0x85ebca6bu ^ seed ^ animated;
    let axes = vec2<f32>(select(1.0,0.0,control(1u)==2.0), select(1.0,0.0,control(1u)==1.0));
    let random_offset = vec2<f32>(unit_hash(hash_input), unit_hash(hash_input ^ 0xc2b2ae35u))*2.0 - 1.0;
    let location = pixel + vec2<i32>(round(random_offset * axes * control(0u)));
    let dimensions = vec2<i32>(i32(params.width), i32(params.height));
    var output = vec4<f32>(0.0);
    if all(location >= vec2<i32>(0)) && all(location < dimensions) {
        output = textureLoad(source, location, 0);
    }
    textureStore(destination, pixel, output);
}
