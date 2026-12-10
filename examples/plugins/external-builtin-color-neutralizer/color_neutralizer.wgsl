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

fn swatch(offset:u32) -> vec3<f32> {
    return vec3<f32>(control(offset),control(offset+1u),control(offset+2u));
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
    let luma=clamp(dot(rgb,vec3<f32>(0.2126,0.7152,0.0722)),0.0,1.0);
    let shadows=1.0-smoothstep(0.0,0.5,luma);
    let highlights=smoothstep(0.5,1.0,luma);
    let midtones=1.0-shadows-highlights;
    let pinning=control(18u)*0.01;
    let gain=1.0-pinning*(1.0-4.0*luma*(1.0-luma));
    let shift=shadows*(swatch(3u)-swatch(0u))
        +midtones*(swatch(9u)-swatch(6u))+highlights*(swatch(15u)-swatch(12u));
    let offset=shift*gain;
    let transformed=0.5+(rgb+offset-0.5)*(1.0+control(22u)*0.01)
        +0.0025*(control(20u)*(1.0-luma)*(1.0-luma)+control(21u)*luma*luma);
    var output=select(mix(max(vec3<f32>(0.0),transformed),rgb,control(19u)*0.01),
        max(vec3<f32>(0.0),0.5+offset),control(23u)>0.5);
    if params.hdr == 0u {
        output = clamp(output, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
