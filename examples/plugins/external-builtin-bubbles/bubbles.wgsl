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

fn random_p(cell:vec2<i32>,salt:u32)->f32{
    let p=bitcast<vec2<u32>>(cell);
    var h=p.x*0x9e3779b1u ^ p.y*0x85ebca77u ^ salt;
    h=(h^(h>>16u))*0x7feb352du;
    h=(h^(h>>15u))*0x846ca68bu;
    return f32((h^(h>>16u))>>8u)*(1.0/16777216.0);
}
fn displaced(p:vec2<f32>)->vec4<f32>{
    let last=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    let q=clamp(p,vec2<f32>(0.0),vec2<f32>(last));
    let a=vec2<i32>(floor(q));
    let b=min(a+1,last);
    return mix(mix(textureLoad(source,a,0),textureLoad(source,vec2<i32>(b.x,a.y),0),fract(q.x)),
        mix(textureLoad(source,vec2<i32>(a.x,b.y),0),textureLoad(source,b,0),fract(q.x)),fract(q.y));
}
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>){
    if gid.x>=params.width || gid.y>=params.height{return;}
    let pixel=vec2<i32>(gid.xy);
    let input=textureLoad(source,pixel,0);
    let under=select(vec4<f32>(0.0),input,control(10u)>0.5);
    let opacity=control(7u)*0.01;
    if control(0u)<=0.0 || control(4u)<=0.0 || opacity<=0.0 {
        textureStore(destination,pixel,under);
        return;
    }
    let frame=vec2<f32>(f32(params.width),f32(params.height));
    let grid=max(1.0,sqrt(control(0u)*frame.y/frame.x));
    let position=(vec2<f32>(pixel)+0.5)/frame.y*grid;
    let time=params.time_seconds;
    let phase=time*control(3u)*6.2831853;
    let wind=-time*control(1u)*0.2*grid;
    let q=position-vec2<f32>(0.0,wind);
    let base=vec2<i32>(floor(q));
    let aa=grid/frame.y;
    let max_radius=min(0.65,control(4u)*0.032*grid);
    let wobble=clamp(control(2u)*0.006,0.0,0.45);
    let seed=u32(control(8u));
    var normal=vec2<f32>(0.0);
    var coverage=0.0;
    var chosen=1e6;
    for(var y=-1;y<=1;y+=1){
        for(var x=-1;x<=1;x+=1){
            let cell=base+vec2<i32>(x,y);
            let anchor=vec2<f32>(cell)+0.5;
            if any(abs(q-anchor)>vec2<f32>(max_radius+0.3+wobble+aa)){continue;}
            let rx=random_p(cell,seed);
            let ry=random_p(cell,seed^0x359u);
            let center=anchor+vec2<f32>((rx-0.5)*0.6+wobble*sin(phase+ry*6.2831853),(ry-0.5)*0.6);
            let radius=max_radius*mix(0.4,1.0,random_p(cell,seed^0x69bu));
            let d=q-center;
            let n=length(d)/max(radius,1e-6);
            if n<chosen && n<1.0+aa/max(radius,1e-6) {
                chosen=n;
                coverage=1.0-smoothstep(max(0.0,radius-aa),radius+aa,length(d));
                normal=d/max(radius,1e-6);
            }
        }
    }
    if coverage<=0.0 {
        textureStore(destination,pixel,under);
        return;
    }
    let radius=clamp(chosen,0.0,1.0);
    let rim=smoothstep(0.7,1.0,radius);
    let facing=max(0.0,1.0-dot(normal+vec2<f32>(0.32,0.34),normal+vec2<f32>(0.32,0.34))*2.9);
    let metal=control(5u)>0.5;
    let shine=pow(facing,select(6.0,14.0,metal));
    let refract=displaced(vec2<f32>(pixel)-normal*control(9u)*(1.0-radius));
    var rgb=refract.rgb/select(1.0,refract.a,refract.a>0.0);
    if metal {rgb=mix(rgb,vec3<f32>(0.18,0.25,0.34),0.5);}
    let shading=u32(control(6u));
    if shading==1u {rgb+=vec3<f32>(0.25*rim);}
    if shading==2u {rgb*=1.0-0.55*rim;}
    let fade=select(select(1.0,1.0-rim,shading==4u),rim,shading==3u);
    let alpha=coverage*opacity*clamp(max(refract.a, max(shine,rim)*0.7),0.0,1.0)*fade;
    rgb+=vec3<f32>(shine+0.15*rim);
    if params.hdr==0u{rgb=clamp(rgb,vec3<f32>(0.0),vec3<f32>(1.0));}
    textureStore(destination,pixel,vec4<f32>(rgb*alpha,alpha)+under*(1.0-alpha));
}
