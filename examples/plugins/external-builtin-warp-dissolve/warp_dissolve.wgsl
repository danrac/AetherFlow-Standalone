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

fn bilinear(pos: vec2<f32>) -> vec4<f32> {
    let hi=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    let p=clamp(pos,vec2<f32>(0.0),vec2<f32>(hi));
    let i=vec2<i32>(floor(p));
    let j=min(i+vec2<i32>(1),hi);
    let f=fract(p);
    let a=mix(textureLoad(source,i,0),textureLoad(source,vec2<i32>(j.x,i.y),0),f.x);
    let b=mix(textureLoad(source,vec2<i32>(i.x,j.y),0),textureLoad(source,j,0),f.x);
    return mix(a,b,f.y);
}

fn sample_or_clear(pos:vec2<f32>) -> vec4<f32> {
    let extent=vec2<f32>(f32(params.width),f32(params.height));
    if any(pos < vec2<f32>(-0.5)) || any(pos >= extent-0.5) { return vec4<f32>(0.0); }
    return bilinear(pos);
}

fn brightness(color:vec4<f32>) -> f32 {
    return dot(clamp(color.rgb,vec3<f32>(0.0),vec3<f32>(1.0)),vec3<f32>(0.2126,0.7152,0.0722));
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let progress=control(0u)*0.01;
    if progress<=0.0 { textureStore(destination,pixel,input); return; }
    if progress>=1.0 { textureStore(destination,pixel,vec4<f32>(0.0)); return; }
    let p=vec2<f32>(pixel);
    let span=max(0.001,control(3u)*0.005);
    let step=max(1.0,control(1u));
    let sx=vec2<f32>(step,0.0);
    let sy=vec2<f32>(0.0,step);
    let lum=brightness(input);
    let left=brightness(bilinear(p-sx));
    let right=brightness(bilinear(p+sx));
    let top=brightness(bilinear(p-sy));
    let bottom=brightness(bilinear(p+sy));
    let derivative=vec2<f32>(right-left,bottom-top)*0.5;
    let signal=vec3<f32>(lum,clamp(abs(lum-(left+right+top+bottom)*0.25)*4.0,0.0,1.0),clamp(length(derivative)*2.0,0.0,1.0));
    let front=progress*(1.0+2.0*span)-span;
    let visibility=smoothstep(front-span,front+span,signal[u32(control(4u))]);
    let offset=derivative*control(2u)*(1.0-visibility)*4.0;
    textureStore(destination,pixel,sample_or_clear(p+offset)*visibility);
}
