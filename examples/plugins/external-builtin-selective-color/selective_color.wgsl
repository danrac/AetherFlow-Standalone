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

fn ink(range_index:u32) -> vec3<f32> {
    let i=range_index*4u+1u;
    return (vec3<f32>(control(i),control(i+1u),control(i+2u))+control(i+3u))*0.01;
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
    let c=clamp(rgb,vec3<f32>(0.0),vec3<f32>(1.0));
    let hi=max(c.r,max(c.g,c.b));
    let low=min(c.r,min(c.g,c.b));
    let mid=clamp(c.r+c.g+c.b-hi-low,low,hi);
    var primary=4u;
    if c.r==hi { primary=0u; }
    else if c.g==hi { primary=2u; }
    var secondary=1u;
    if c.r==low { secondary=3u; }
    else if c.g==low { secondary=5u; }
    let whites=max(0.0,2.0*low-1.0);
    let blacks=max(0.0,1.0-2.0*hi);
    let neutrals=clamp(1.0-abs(hi-0.5)-abs(low-0.5),0.0,1.0);
    let adjustments=ink(primary)*(hi-mid)+ink(secondary)*(mid-low)
        +ink(6u)*whites+ink(7u)*neutrals+ink(8u)*blacks;
    let factor=select(max(vec3<f32>(0.0),1.0-rgb),vec3<f32>(1.0),control(0u)>0.5);
    var output=max(vec3<f32>(0.0),rgb-adjustments*factor);
    if params.hdr == 0u {
        output = clamp(output, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
