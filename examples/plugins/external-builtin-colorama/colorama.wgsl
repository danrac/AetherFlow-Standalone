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

fn gradient(value:f32,colors:array<vec3<f32>,3>,cycle:bool,interpolate:bool) -> vec3<f32> {
    let position=value*select(2.0,3.0,cycle);
    let start=min(u32(floor(position)),2u);
    let next=(start+1u)%3u;
    return mix(colors[start],colors[next],select(0.0,fract(position),interpolate));
}

fn color_palette(palette:u32,value:f32,interpolate:bool) -> vec3<f32> {
    switch palette {
        case 1u: { return vec3<f32>(value); }
        case 2u: { return gradient(value,array(vec3<f32>(0.08,0.0,0.0),vec3<f32>(0.85,0.12,0.01),vec3<f32>(1.0,0.95,0.34)),false,interpolate); }
        case 3u: { return gradient(value,array(vec3<f32>(0.01,0.04,0.15),vec3<f32>(0.12,0.52,0.88),vec3<f32>(0.83,1.0,1.0)),false,interpolate); }
        case 4u: { return vec3<f32>(value,0.0,0.0); }
        case 5u: { return vec3<f32>(0.0,value,0.0); }
        case 6u: { return vec3<f32>(0.0,0.0,value); }
        case 7u: { return gradient(value,array(vec3<f32>(1.0,0.72,0.72),vec3<f32>(0.72,1.0,0.72),vec3<f32>(0.72,0.72,1.0)),true,interpolate); }
        case 8u: {
            return gradient(value,array(vec3<f32>(control(13u),control(14u),control(15u)),
                vec3<f32>(control(16u),control(17u),control(18u)),
                vec3<f32>(control(19u),control(20u),control(21u))),true,interpolate);
        }
        default: { return from_hls(select(floor(value*6.0)/6.0,value,interpolate),0.5,1.0); }
    }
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
    let h=hls(rgb);
    var phase=dot(rgb,vec3<f32>(0.2126,0.7152,0.0722));
    switch u32(control(0u)) {
        case 1u: { phase=rgb.r; }
        case 2u: { phase=rgb.g; }
        case 3u: { phase=rgb.b; }
        case 4u: { phase=h.x; }
        case 5u: { phase=h.y; }
        case 6u: { phase=h.z; }
        case 7u: { phase=max(rgb.r,max(rgb.g,rgb.b)); }
        case 8u: { phase=input.a; }
        case 9u: { phase=0.0; }
        default: {}
    }
    let mapped=color_palette(u32(control(2u)),fract(clamp(phase,0.0,1.0)*control(3u)+control(1u)/360.0),control(4u)>0.5);
    var color=mapped;
    let converted=hls(mapped);
    switch u32(control(5u)) {
        case 1u: { color=vec3<f32>(mapped.r,rgb.gb); }
        case 2u: { color=vec3<f32>(rgb.r,mapped.g,rgb.b); }
        case 3u: { color=vec3<f32>(rgb.rg,mapped.b); }
        case 4u: { color=from_hls(converted.x,h.y,h.z); }
        case 5u: { color=from_hls(h.x,converted.y,h.z); }
        case 6u: { color=from_hls(h.x,h.y,converted.z); }
        case 7u: {
            let peak=max(rgb.r,max(rgb.g,rgb.b));
            let target_value=max(mapped.r,max(mapped.g,mapped.b));
            color=select(vec3<f32>(target_value),rgb*(target_value/max(1e-6,peak)),peak>1e-6);
        }
        case 8u: { color=vec3<f32>(mapped.rg,rgb.b); }
        case 9u: { color=vec3<f32>(rgb.r,mapped.gb); }
        case 10u: { color=vec3<f32>(mapped.r,rgb.g,mapped.b); }
        case 11u: { color=rgb; }
        default: {}
    }
    var mask=1.0;
    let matching=u32(control(6u));
    if matching!=0u {
        let key=vec3<f32>(control(7u),control(8u),control(9u));
        let key_hls=hls(key);
        let angle=fract(h.x-key_hls.x+0.5)-0.5;
        var distance=length(rgb-key)*0.577350269;
        if matching==2u { distance=select(1.0,2.0*abs(angle),min(h.z,key_hls.z)>0.02); }
        if matching==3u {
            let a=h.z*(1.0-abs(2.0*h.y-1.0));
            let b=key_hls.z*(1.0-abs(2.0*key_hls.y-1.0));
            distance=0.5*sqrt(max(0.0,a*a+b*b-2.0*a*b*cos(angle*6.28318530718)));
        }
        let t=control(10u)*0.01;
        let s=control(11u)*0.01;
        mask=select(0.0,1.0,distance<=t);
        if s>0.0 { mask=1.0-smoothstep(t,t+s,distance); }
    }
    var output=mix(rgb,color,mask*(1.0-control(12u)*0.01));
    if params.hdr == 0u {
        output = clamp(output, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
