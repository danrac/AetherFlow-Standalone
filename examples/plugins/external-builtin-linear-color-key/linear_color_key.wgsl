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

fn chroma(color:vec3<f32>) -> vec2<f32> {
    let sum=color.r+color.g+color.b;
    return select(vec2<f32>(0.333333333),color.rg/max(1e-6,sum),sum>1e-6);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let view=u32(control(0u));
    if view==1u { textureStore(destination,pixel,input); return; }
    let key=vec3<f32>(control(1u),control(2u),control(3u));
    let match_mode=u32(control(4u));
    var distance=length(rgb-key)*0.577350269;
    if match_mode==1u {
        let color_hls=hls(rgb);
        let key_hls=hls(key);
        let delta=abs(fract(color_hls.x-key_hls.x+0.5)-0.5);
        distance=select(1.0,2.0*delta,color_hls.z>=0.02);
    }
    if match_mode==2u { distance=length(chroma(rgb)-chroma(key))*0.707106781; }
    let tolerance=control(5u)*0.01;
    let softness=control(6u)*0.01;
    var keep=select(0.0,1.0,distance>tolerance);
    if softness>0.0 { keep=clamp((distance-tolerance)/softness,0.0,1.0); }
    keep=select(keep,1.0-keep,control(7u)>0.5);
    let alpha=input.a*keep;
    textureStore(destination,pixel,select(input*keep,vec4<f32>(vec3<f32>(alpha),1.0),view==2u));
}
