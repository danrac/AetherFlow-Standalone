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

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let view=control(0u)>0.5;
    let shifts=vec3<f32>(control(1u)/360.0,control(2u)*0.01,control(3u)*0.01);
    if !view && all(shifts==vec3<f32>(0.0)) {
        textureStore(destination,pixel,input);
        return;
    }
    let key=vec3<f32>(control(4u),control(5u),control(6u));
    let original=hls(rgb);
    let selected=hls(key);
    let match_mode=u32(control(9u));
    let hue_distance=2.0*abs(fract(original.x-selected.x+0.5)-0.5);
    let valid_hue=min(original.z,selected.z)>0.02;
    var distance=length(rgb-key)/sqrt(3.0);
    if match_mode==1u { distance=select(1.0,hue_distance,valid_hue); }
    if match_mode==2u {
        let c=original.z*(1.0-abs(2.0*original.y-1.0));
        let k=selected.z*(1.0-abs(2.0*selected.y-1.0));
        distance=0.5*sqrt(max(0.0,c*c+k*k-2.0*c*k*cos(hue_distance*3.14159265359)));
    }
    let tolerance=control(7u)*0.01;
    let softness=control(8u)*0.01;
    var mask=select(0.0,1.0,distance<=tolerance);
    if softness>0.0 {
        mask=1.0-smoothstep(tolerance,tolerance+softness,distance);
    }
    mask=select(mask,1.0-mask,control(10u)>0.5);
    let adjusted=original+shifts*vec3<f32>(1.0,select(original.y,1.0-original.y,shifts.y>=0.0),
        select(original.z,1.0-original.z,shifts.z>=0.0));
    let corrected=from_hls(adjusted.x,adjusted.y,adjusted.z);
    let output=select(mix(rgb,corrected,mask),vec3<f32>(mask),view);
    textureStore(destination,pixel,vec4<f32>(output*input.a,input.a));
}
