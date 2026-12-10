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

fn hash(index:u32,seed:u32) -> f32 {
    var word=index*0x85ebca6bu^seed;
    word=(word^(word>>16u))*0x7feb352du;
    word=(word^(word>>15u))*0x846ca68bu;
    return f32((word^(word>>16u))>>8u)*(1.0/16777216.0);
}

fn bolt(a:vec2<f32>,b:vec2<f32>,normal:vec2<f32>,t:f32,span:f32,turbulence:f32,seed:u32) -> vec2<f32> {
    // A triangular envelope pins both endpoints. Each cell sample is stable
    // across time unless Conductivity State is deliberately changed.
    let perturbation=hash(u32(round(t*4096.0)),seed)*2.0-1.0;
    let envelope=1.0-abs(2.0*t-1.0);
    return mix(a,b,t)+normal*(perturbation*envelope*span*0.1*turbulence);
}

fn segment_distance(point:vec2<f32>,a:vec2<f32>,b:vec2<f32>) -> f32 {
    let line=b-a;
    let t=clamp(dot(point-a,line)/max(1e-6,dot(line,line)),0.0,1.0);
    return length(point-(a+t*line));
}

fn coverage(distance:f32,radius:f32) -> f32 {
    return clamp(radius-distance+0.5,0.0,1.0)*select(0.0,1.0,radius>0.0);
}

fn glow_energy(distance:f32,radius:f32) -> f32 {
    if radius<=0.0 { return 0.0; }
    let falloff=clamp(1.0-distance/radius,0.0,1.0);
    return falloff*falloff;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0,input.a,input.a>0.0);
    let size=vec2<f32>(f32(params.width),f32(params.height));
    let point=vec2<f32>(gid.xy)+0.5;
    let a=vec2<f32>(control(0u),control(1u))*size;
    let b=vec2<f32>(control(2u),control(3u))*size;
    let core_radius=control(5u);
    let glow_radius=control(10u);
    let base=select(vec4<f32>(0.0),input,control(19u)>0.5);
    let span=length(b-a);
    let axis=(b-a)/max(0.001,span);
    let normal=vec2<f32>(-axis.y,axis.x);
    let along=dot(point-a,axis)/max(0.001,span);
    let across=dot(point-a,normal);
    let turbulence=control(15u);
    let fork_amount=control(16u)*0.01;
    let halo=max(core_radius,glow_radius)+2.0;
    let reach=halo+span*(0.1*turbulence+0.3*fork_amount);
    if span<0.001 || abs(across)>reach || along<-reach/span || along>1.0+reach/span {
        textureStore(destination,pixel,base);
        return;
    }
    let seed=u32(floor(control(4u)*47.0));
    let divisions=control(18u);
    let index=clamp(floor(along*divisions),0.0,divisions-1.0);
    var core=0.0;
    var glow=0.0;
    for (var j=-1;j<=1;j++) {
        let t=clamp(index+f32(j),0.0,divisions-1.0);
        let s=t/divisions;
        let e=(t+1.0)/divisions;
        let p0=bolt(a,b,normal,s,span,turbulence,seed);
        let p1=bolt(a,b,normal,e,span,turbulence,seed);
        let distance=segment_distance(point,p0,p1);
        let visibility=1.0-control(17u)*s;
        core=max(core,coverage(distance,core_radius)*visibility);
        glow=max(glow,glow_energy(distance,glow_radius)*visibility);
    }
    if fork_amount>0.0 {
        for (var branch=0u;branch<3u;branch++) {
            let root=(f32(branch)+1.0)*0.22;
            let sign=select(-1.0,1.0,hash(branch,seed)>0.5);
            let fork=bolt(a,b,normal,root,span,turbulence,seed);
            let tip=fork+axis*(span*0.20)+normal*sign*span*0.3*fork_amount;
            let distance=segment_distance(point,fork,tip);
            core=max(core,coverage(distance,core_radius*0.5)*fork_amount);
            glow=max(glow,glow_energy(distance,glow_radius*0.65)*fork_amount);
        }
    }
    core*=control(6u)*0.01;
    glow*=control(11u)*0.01;
    let color=vec3<f32>(control(7u),control(8u),control(9u))*core + vec3<f32>(control(12u),control(13u),control(14u))*glow;
    let alpha=max(core,glow);
    let opacity=base.a+alpha*(1.0-base.a);
    let rgb_out=base.rgb+color;
    let out_rgb=select(rgb_out,min(rgb_out,vec3<f32>(opacity)),params.hdr==0u);
    textureStore(destination,pixel,vec4<f32>(out_rgb,opacity));
}
