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

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let progress=control(0u)*0.01;
    if progress<=0.0 { textureStore(destination,pixel,input); return; }
    if progress>=1.0 { textureStore(destination,pixel,vec4<f32>(0.0)); return; }
    let extent=vec2<f32>(f32(params.width),f32(params.height));
    let center=vec2<f32>(control(1u),control(2u))*extent-0.5;
    let angle=radians(control(3u));
    let tangent=vec2<f32>(cos(angle),sin(angle));
    let normal=vec2<f32>(-tangent.y,tangent.x);
    let delta=vec2<f32>(pixel)-center;
    let u=dot(delta,tangent);
    let v=dot(delta,normal);
    let width=max(0.5,control(5u));
    let amplitude=width*control(4u)*0.005;
    let phase=fract(u/width);
    let spike=1.0-4.0*abs(phase-0.5);
    var teeth=spike;
    switch u32(control(6u)) {
        case 1u: { teeth=clamp(spike*2.0,-1.0,1.0); }
        case 2u: { teeth=select(-1.0,1.0,phase<0.5); }
        case 3u: { teeth=sin(phase*6.283185307); }
        default: {}
    }
    let outer=abs(dot(extent*0.5-0.5-center,normal))+dot(abs(normal),extent*0.5);
    let opening=progress*(outer+2.0*amplitude+1.0);
    let distance=v-teeth*amplitude;
    var result=vec4<f32>(0.0);
    if abs(distance)>opening {
        result=sample_or_clear(vec2<f32>(pixel)-normal*sign(distance)*opening);
    }
    textureStore(destination,pixel,result);
}
