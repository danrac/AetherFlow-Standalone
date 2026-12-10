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

fn lab(rgb:vec3<f32>) -> vec3<f32> {
    let c=clamp(rgb,vec3<f32>(0.0),vec3<f32>(1.0));
    let xyz=vec3<f32>(dot(c,vec3<f32>(0.4124564,0.3575761,0.1804375))/0.95047,
        dot(c,vec3<f32>(0.2126729,0.7151522,0.0721750)),
        dot(c,vec3<f32>(0.0193339,0.1191920,0.9503041))/1.08883);
    let f=select(7.787037*xyz+16.0/116.0,pow(xyz,vec3<f32>(1.0/3.0)),xyz>vec3<f32>(0.0088564517));
    return vec3<f32>((116.0*f.y-16.0)*2.55,500.0*(f.x-f.y)+128.0,200.0*(f.y-f.z)+128.0);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let color_space=u32(control(1u));
    var value=rgb*255.0;
    if color_space==0u { value=lab(rgb); }
    if color_space==1u {
        value=255.0*vec3<f32>(dot(rgb,vec3<f32>(0.299,0.587,0.114)),
            dot(rgb,vec3<f32>(-0.14713,-0.28886,0.436)),dot(rgb,vec3<f32>(0.615,-0.51499,-0.10001)))
            +vec3<f32>(0.0,128.0,128.0);
    }
    let lower=vec3<f32>(control(2u),control(4u),control(6u));
    let upper=vec3<f32>(control(3u),control(5u),control(7u));
    let distance=max(lower-value,value-upper);
    let distance_outside=max(distance.x,max(distance.y,distance.z));
    let fuzz=control(0u);
    var keep=select(0.0,1.0,distance_outside>0.0);
    if fuzz>0.0 { keep=clamp(distance_outside/fuzz,0.0,1.0); }
    textureStore(destination,pixel,input*keep);
}
