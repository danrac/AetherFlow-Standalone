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

fn sample_noise(point: vec2<u32>, seed: u32, index: i32, cycle: i32) -> f32 {
    var frame=index;
    if cycle>0 { frame=((index%cycle)+cycle)%cycle; }
    var hash=point.x*0x9e3779b9u ^ point.y*0x85ebca6bu ^ seed ^ bitcast<u32>(frame)*0xc2b2ae35u;
    hash=(hash ^ (hash>>16u))*0x7feb352du;
    hash=(hash ^ (hash>>15u))*0x846ca68bu;
    return f32((hash ^ (hash>>16u))>>8u)/16777216.0;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let amount=control(1u)*0.01;
    if amount==0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let noise=u32(control(0u));
    let phase=control(5u)/360.0+select(0.0,params.time_seconds,noise>=2u);
    let index=i32(floor(phase));
    let period=select(0,i32(control(7u)),control(6u)>0.5);
    let seed=u32(control(4u));
    let a=sample_noise(gid.xy,seed,index,period);
    let b=sample_noise(gid.xy,seed,index+1,period);
    let phase_blend=select(0.0,smoothstep(0.0,1.0,fract(phase)),noise>=2u);
    let value=mix(a,b,phase_blend);
    let grain=select(value,value*value,noise%2u==1u);
    let alpha=input.a;
    var output=alpha;
    switch u32(control(2u)) {
        case 0u: { output=alpha+grain*amount; }
        case 1u: { output=select(0.0,alpha+grain*amount,alpha>0.0); }
        case 2u: { output=alpha*(1.0+(2.0*grain-1.0)*amount); }
        default: { output=alpha+(2.0*grain-1.0)*amount*4.0*alpha*(1.0-alpha); }
    }
    let overflow=u32(control(3u));
    if overflow==1u { output=1.0-abs(1.0-2.0*fract(output*0.5)); }
    if overflow==2u && (output<0.0 || output>1.0) { output=fract(output); }
    output=clamp(output,0.0,1.0);
    textureStore(destination,pixel,vec4<f32>(rgb*output,output));
}
