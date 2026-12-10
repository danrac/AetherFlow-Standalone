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

fn hls(rgb: vec3<f32>) -> vec3<f32> {
    let c = clamp(rgb,vec3<f32>(0.0),vec3<f32>(1.0));
    let hi = max(c.r,max(c.g,c.b));
    let lo = min(c.r,min(c.g,c.b));
    let light = (hi+lo)*0.5;
    let chroma = hi-lo;
    if chroma<1e-6 { return vec3<f32>(0.0,light,0.0); }
    var sector = (c.r-c.g)/chroma+4.0;
    if hi==c.r { sector=(c.g-c.b)/chroma; }
    else if hi==c.g { sector=(c.b-c.r)/chroma+2.0; }
    return vec3<f32>(fract(sector/6.0),light,chroma/max(1e-6,1.0-abs(hi+lo-1.0)));
}

fn from_hls(h: f32,l: f32,s: f32) -> vec3<f32> {
    let light = clamp(l,0.0,1.0);
    let chroma = (1.0-abs(2.0*light-1.0))*clamp(s,0.0,1.0);
    let wave = clamp(abs(fract(h+vec3<f32>(0.0,2.0/3.0,1.0/3.0))*6.0-3.0)-1.0,
        vec3<f32>(0.0),vec3<f32>(1.0));
    return light+chroma*(wave-0.5);
}

fn random_value(point: vec2<i32>, index: i32, seed: u32) -> f32 {
    let coord=bitcast<vec2<u32>>(point);
    var hash=coord.x*0x9e3779b9u ^ coord.y*0x85ebca6bu ^ bitcast<u32>(index)*0xc2b2ae35u ^ seed;
    hash=(hash ^ (hash>>16u))*0x7feb352du;
    hash=(hash ^ (hash>>15u))*0x846ca68bu;
    return f32((hash ^ (hash>>16u))>>8u)/8388608.0-1.0;
}

fn time_noise(point: vec2<i32>, phase: f32, seed: u32) -> f32 {
    let frame=i32(floor(phase));
    return mix(random_value(point,frame,seed),random_value(point,frame+1,seed),
        smoothstep(0.0,1.0,fract(phase)));
}

fn signal(point: vec2<f32>, phase: f32, seed: u32, style: u32) -> f32 {
    if style!=2u {
        let value=time_noise(vec2<i32>(point),phase,seed);
        return select(value,value*abs(value),style==1u);
    }
    let corner=vec2<i32>(floor(point));
    let frac_point=fract(point);
    let blend=frac_point*frac_point*(3.0-2.0*frac_point);
    let near=mix(time_noise(corner,phase,seed),time_noise(corner+vec2<i32>(1,0),phase,seed),blend.x);
    let far=mix(time_noise(corner+vec2<i32>(0,1),phase,seed),
        time_noise(corner+vec2<i32>(1,1),phase,seed),blend.x);
    return clamp(mix(near,far,blend.y)*1.5,-1.0,1.0);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let strength=vec3<f32>(control(1u),control(2u),control(3u))*0.01;
    if all(strength==vec3<f32>(0.0)) || input.a<=0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let style=u32(control(0u));
    let basis=mat2x2<f32>(vec2<f32>(control(32u),control(33u)),vec2<f32>(control(34u),control(35u)));
    let local=basis*vec2<f32>(gid.xy)+vec2<f32>(control(36u),control(37u));
    let point=select(floor(local),local/max(0.1,control(4u)),style==2u);
    let phase=params.time_seconds*control(5u);
    let delta=vec3<f32>(signal(point,phase,0x51f3u,style)*0.5,
        signal(point,phase,0xc8a3u,style),signal(point,phase,0x9af3u,style))*strength;
    let shifted=hls(rgb)+delta;
    let output=from_hls(shifted.x,shifted.y,shifted.z);
    textureStore(destination,pixel,vec4<f32>(output*input.a,input.a));
}
