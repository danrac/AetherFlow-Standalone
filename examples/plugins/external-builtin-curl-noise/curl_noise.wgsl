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

@group(0) @binding(3) var original: texture_2d<f32>;

fn random_cell(p:vec2<i32>,seed:u32) -> f32 {
    var word=(bitcast<u32>(p.x)*0x85ebca6bu)^(bitcast<u32>(p.y)*0xc2b2ae35u)^seed;
    word=(word^(word>>16u))*0x7feb352du;
    word=(word^(word>>15u))*0x846ca68bu;
    return f32((word^(word>>16u))>>8u)*(1.0/16777216.0);
}

// Gradient of cubic planar value noise. Taking its perpendicular gives a
// divergence-free flow before raster sampling and boundary handling.
fn gradient(p:vec2<f32>, seed:u32) -> vec2<f32> {
    let cell=vec2<i32>(floor(p));
    let f=fract(p);
    let t=f*f*(3.0-2.0*f);
    let derivative=6.0*f*(1.0-f);
    let a=random_cell(cell,seed);
    let b=random_cell(cell+vec2<i32>(1,0),seed);
    let c=random_cell(cell+vec2<i32>(0,1),seed);
    let d=random_cell(cell+vec2<i32>(1,1),seed);
    return derivative*vec2<f32>(mix(b-a,d-c,t.y),mix(c-a,d-b,t.x));
}

fn index_for(p:vec2<i32>,size:vec2<i32>,wrap:bool) -> vec2<i32> {
    if wrap { return ((p%size)+size)%size; }
    return clamp(p,vec2<i32>(0),size-1);
}

fn sample_grid(image:texture_2d<f32>,position:vec2<f32>,size:vec2<i32>,wrap:bool) -> vec4<f32> {
    let p=vec2<i32>(floor(position));
    let f=fract(position);
    let a=textureLoad(image,index_for(p,size,wrap),0);
    let b=textureLoad(image,index_for(p+vec2<i32>(1,0),size,wrap),0);
    let c=textureLoad(image,index_for(p+vec2<i32>(0,1),size,wrap),0);
    let d=textureLoad(image,index_for(p+vec2<i32>(1,1),size,wrap),0);
    return mix(mix(a,b,f.x),mix(c,d,f.x),f.y);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel=vec2<i32>(gid.xy);
    let size=vec2<i32>(i32(params.width),i32(params.height));
    let flow_view=control(0u)>0.5;
    let amount=control(1u);
    if !flow_view && amount==0.0 {
        textureStore(destination,pixel,textureLoad(original,pixel,0));
        return;
    }
    if params.stage_index==0u {
        let theta=radians(control(3u));
        let c=cos(theta);
        let s=sin(theta);
        let rotation=mat2x2<f32>(c,-s,s,c);
        let center=vec2<f32>(control(4u),control(5u))*vec2<f32>(size);
        let offset=vec2<f32>(control(7u)/180.0,-control(7u)/270.0);
        let xy=rotation*(vec2<f32>(gid.xy)+0.5-center)/max(control(2u),0.5)+offset;
        let seed=u32(control(10u));
        let layers=control(6u);
        var derivative=vec2<f32>(0.0);
        var scale=1.0;
        var weight=0.75;
        for (var i=0u;i<u32(ceil(layers));i++) {
            derivative+=gradient(xy*scale,seed+i*563u)*weight*clamp(layers-f32(i),0.0,1.0);
            scale*=2.0;
            weight*=0.60;
        }
        let curl=transpose(rotation)*vec2<f32>(derivative.y,-derivative.x);
        if flow_view {
            textureStore(destination,pixel,vec4<f32>(clamp(0.5+curl*0.5,vec2<f32>(0.0),vec2<f32>(1.0)),0.5,1.0));
        } else {
            textureStore(destination,pixel,vec4<f32>(curl,0.0,1.0));
        }
        return;
    }
    let wrap=control(9u)>0.5;
    let steps=u32(control(8u));
    let step=amount/f32(steps);
    var point=vec2<f32>(pixel);
    for (var i=0u;i<steps;i++) {
        point-=sample_grid(source,point,size,wrap).xy*step;
    }
    textureStore(destination,pixel,sample_grid(original,point,size,wrap));
}
