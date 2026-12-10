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

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let dimensions=vec2<f32>(f32(params.width),f32(params.height));
    let a=vec2<f32>(control(0u),control(1u))*dimensions-0.5;
    let b=vec2<f32>(control(2u),control(3u))*dimensions-0.5;
    let span=length(b-a);
    let radius=control(4u)*0.5;
    if span < 1e-5 || radius <= 0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let tangent=(b-a)/span;
    let normal=vec2<f32>(-tangent.y,tangent.x);
    let pos=vec2<f32>(pixel);
    let d=dot(pos-a,normal);
    let along=dot(pos-a,tangent);
    let distance=abs(d);
    let shoulder=radius*control(5u)*0.01;
    if along < 0.0 || along > span || distance > radius+shoulder {
        textureStore(destination,pixel,input);
        return;
    }
    let center=pos-normal*d;
    let style=u32(control(7u));
    let edge=radius+1.0;
    let side=select(-1.0,1.0,d>=0.0);
    let mirror=control(6u)*0.005;
    var replacement=input;
    switch style {
        case 0u: {
            replacement=mix(bilinear(center-normal*edge),bilinear(center+normal*edge),clamp((d+edge)/(2.0*edge),0.0,1.0));
        }
        case 1u: {
            let shift=normal*(side*(d*side+2.0*(radius-min(distance,radius))+1.0));
            replacement=mix(bilinear(center+shift),bilinear(center-shift),mirror);
        }
        default: {
            if abs(normal.x)>1e-5 {
                let shift=vec2<f32>((max(0.0,radius-distance)+1.0)/abs(normal.x)*select(-1.0,1.0,d*normal.x>=0.0),0.0);
                replacement=mix(bilinear(pos+shift),bilinear(pos-shift),mirror);
            }
        }
    }
    var coverage=1.0;
    if shoulder>0.0 { coverage=1.0-smoothstep(radius,radius+shoulder,distance); }
    textureStore(destination,pixel,mix(input,replacement,coverage));
}
