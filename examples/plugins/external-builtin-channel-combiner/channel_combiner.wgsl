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
    let mode=u32(control(0u));
    let out_channel=u32(control(1u));
    let invert=control(2u)>0.5;
    var alpha=input.a;
    var output=rgb;
    let comp=hls(rgb);
    if mode<4u {
        switch mode {
            case 0u: { output=comp; }
            case 1u: { output=from_hls(rgb.r,rgb.g,rgb.b); }
            case 2u: {
                let y=dot(rgb,vec3<f32>(0.299,0.587,0.114));
                output=vec3<f32>(y,0.5+0.492*(rgb.b-y),0.5+0.877*(rgb.r-y));
            }
            default: {
                let u=rgb.g-0.5;
                let v=rgb.b-0.5;
                output=vec3<f32>(rgb.r+1.140*v,rgb.r-0.395*u-0.581*v,rgb.r+2.032*u);
            }
        }
        output=select(output,1.0-output,invert);
    } else {
        let channels=array<f32,10>(rgb.r,rgb.g,rgb.b,input.a,comp.y,comp.x,comp.z,
            dot(rgb,vec3<f32>(0.2126,0.7152,0.0722)),max(rgb.r,max(rgb.g,rgb.b)),min(rgb.r,min(rgb.g,rgb.b)));
        let value=select(channels[mode-4u],1.0-channels[mode-4u],invert);
        switch out_channel {
            case 0u: { output=vec3<f32>(value,0.0,0.0); }
            case 1u: { output=vec3<f32>(0.0,value,0.0); }
            case 2u: { output=vec3<f32>(0.0,0.0,value); }
            case 3u: { output=vec3<f32>(1.0); alpha=clamp(value,0.0,1.0); }
            case 5u: { output=from_hls(value,0.5,1.0); }
            case 6u: { output=from_hls(0.0,0.5,value); }
            case 8u: { output=from_hls(comp.x,comp.y,comp.z*value); }
            default: { output=vec3<f32>(value); }
        }
    }
    if input.a==0.0 && mode!=7u { output=vec3<f32>(0.0); alpha=0.0; }
    alpha=select(alpha,1.0,control(3u)>0.5);
    output=max(output,vec3<f32>(0.0));
    if params.hdr==0u { output=min(output,vec3<f32>(1.0)); }
    textureStore(destination,pixel,vec4<f32>(output*alpha,alpha));
}
