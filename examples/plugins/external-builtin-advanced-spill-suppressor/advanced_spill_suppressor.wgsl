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

fn primary(color:vec3<f32>) -> u32 {
    if color.g>=color.r && color.g>=color.b { return 1u; }
    if color.b>=color.r && color.b>=color.g { return 2u; }
    return 0u;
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
    const LUMA:vec3<f32>=vec3<f32>(0.2126,0.7152,0.0722);
    let ultra=control(0u)>0.5;
    let key=vec3<f32>(control(2u),control(3u),control(4u));
    let channel=primary(key);
    let a=rgb[(channel+1u)%3u];
    let b=rgb[(channel+2u)%3u];
    let boundary=mix(max(a,b),0.5*(a+b),control(7u)*0.01);
    var weight=1.0;
    if ultra {
        let color_hls=hls(rgb);
        let key_hls=hls(key);
        let distance=2.0*abs(fract(color_hls.x-key_hls.x+0.5)-0.5);
        let tolerance=control(5u)*0.01;
        weight=1.0-clamp(distance/max(1e-6,tolerance),0.0,1.0);
        weight=select(weight,1.0,tolerance==1.0);
    }
    let spill=max(0.0,rgb[channel]-boundary)*weight*control(1u)*0.01;
    var output=rgb;
    output[channel]-=spill;
    output+=spill*(LUMA[channel]*control(9u)*0.01+select(0.0,control(8u)/300.0,ultra));
    let amount=select(0.0,control(6u)*0.01*min(1.0,4.0*spill),ultra);
    output=mix(output,vec3<f32>(dot(output,LUMA)),amount);
    if params.hdr == 0u {
        output = clamp(output, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
