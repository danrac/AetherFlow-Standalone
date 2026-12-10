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

fn random(cell:vec2<i32>,slab:u32,salt:u32)->f32 {
    let p=bitcast<vec2<u32>>(cell);
    var r=p.x*0x9e3779b1u ^ p.y*0x85ebca77u ^ slab*0xc2b2ae3du ^ salt;
    r=(r^(r>>16u))*0x7feb352du;
    r=(r^(r>>15u))*0x846ca68bu;
    return f32((r^(r>>16u))>>8u)*(1.0/16777216.0);
}
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>){
    if gid.x>=params.width || gid.y>=params.height{return;}
    let p=vec2<i32>(gid.xy);
    let image=textureLoad(source,p,0);
    let mix_ratio=control(5u)*0.01;
    if mix_ratio>=1.0 {
        textureStore(destination,p,image);
        return;
    }
    let frame=vec2<f32>(f32(params.width),f32(params.height));
    let center=frame*vec2<f32>(control(6u),control(7u));
    let position=vec2<f32>(gid.xy)+0.5;
    let step=control(3u);
    let time=control(2u)/360.0+params.time_seconds*control(1u)*0.25;
    let seed=u32(control(8u));
    let spread=control(0u)*0.005;
    let size=control(4u)*0.005;
    var output=vec4<f32>(0.0);
    for(var slab=0u;slab<4u;slab+=1u){
        let z=fract(f32(slab)*0.25+time);
        let perspective=1.0/(1.0-0.82*z);
        let q=(center+(position-center)/perspective)/step;
        let cell=vec2<i32>(floor(q));
        if random(cell,slab,seed^0xc2u)<0.56 {continue;}
        let random_xy=vec2<f32>(random(cell,slab,seed),random(cell,slab,seed^0x411u))-0.5;
        let spot=vec2<f32>(cell)+0.5+random_xy*min(0.85,spread);
        let tint_point=vec2<i32>(floor(spot*step));
        if any(tint_point<vec2<i32>(0)) || any(tint_point>=vec2<i32>(frame)){continue;}
        let radius=clamp(size*mix(0.2,0.65,random(cell,slab,seed^0x832u)),0.0,0.50);
        let aa=0.6/(step*perspective);
        let fade=smoothstep(0.0,0.16,z)*(1.0-smoothstep(0.78,1.0,z));
        let coverage=(1.0-smoothstep(max(0.0,radius-aa),radius+aa,length(q-spot)))*fade;
        if radius<=0.0 || coverage<=0.0 {continue;}
        let color=textureLoad(source,tint_point,0)*coverage;
        output=color+output*(1.0-color.a);
    }
    textureStore(destination,p,mix(output,image,mix_ratio));
}
