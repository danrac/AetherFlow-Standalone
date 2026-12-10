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

fn blend_pattern(input: vec4<f32>, color: vec3<f32>, alpha: f32, mode: u32) -> vec4<f32> {
    if mode==0u { return vec4<f32>(color*alpha*input.a,alpha*input.a); }
    if mode==4u { return input*alpha; }
    if mode==5u { return input*(1.0-alpha); }
    let straight=input.rgb/select(1.0,input.a,input.a>0.0);
    var blended=color;
    if mode==2u { blended=straight+color; }
    if mode==3u { blended=straight*color; }
    let rgb=input.rgb*(1.0-alpha)+alpha*(color*(1.0-input.a)+blended*input.a);
    let out_alpha=alpha+input.a*(1.0-alpha);
    return vec4<f32>(select(rgb,min(rgb,vec3<f32>(out_alpha)),params.hdr==0u),out_alpha);
}

fn hash_noise(point: vec2<i32>) -> f32 {
    let cell=bitcast<vec2<u32>>(point);
    var hash=cell.x*0x9e3779b9u ^ cell.y*0x85ebca6bu ^ 0xad13u;
    hash=(hash^(hash>>16u))*0x7feb352du;
    hash=(hash^(hash>>15u))*0x846ca68bu;
    return f32((hash^(hash>>16u))>>8u)/16777216.0-0.5;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source,pixel,0);
    let basis = mat2x2<f32>(vec2<f32>(control(32u),control(33u)),vec2<f32>(control(34u),control(35u)));
    let local = basis*vec2<f32>(gid.xy)+vec2<f32>(control(36u),control(37u))+vec2<f32>(0.5);
    let extent = vec2<f32>(control(38u),control(39u));
    let soft=control(20u);
    var total=0.0;
    var sum=vec3<f32>(0.0);
    for (var i=0u; i<4u; i++) {
        let index=i*5u;
        let anchor=extent*vec2<f32>(control(index),control(index+1u));
        let delta=local-anchor;
        let weight=1.0/(dot(delta,delta)+soft*soft);
        sum+=weight*vec3<f32>(control(index+2u),control(index+3u),control(index+4u));
        total+=weight;
    }
    let dither=hash_noise(vec2<i32>(floor(local)))*control(21u)*0.0001;
    let rgb=clamp(sum/total+dither,vec3<f32>(0.0),vec3<f32>(1.0));
    textureStore(destination,pixel,blend_pattern(input,rgb,control(22u)*0.01,u32(control(23u))));
}
