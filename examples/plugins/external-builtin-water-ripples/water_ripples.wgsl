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

fn random_cell(cell:vec2<i32>,slot:i32,salt:u32)->f32 {
    let bits=bitcast<vec3<u32>>(vec3<i32>(cell,slot));
    var n=bits.x*0x9e3779b1u ^ bits.y*0x85ebca77u ^ bits.z*0xc2b2ae3du ^ salt;
    n=(n^(n>>16u))*0x7feb352du;
    n=(n^(n>>15u))*0x846ca68bu;
    return f32((n^(n>>16u))>>8u)*(1.0/16777216.0);
}

fn sample_surface(xy:vec2<f32>)->vec4<f32> {
    let max_xy=vec2<i32>(i32(params.width)-1,i32(params.height)-1);
    let p=clamp(xy,vec2<f32>(0.0),vec2<f32>(max_xy));
    let a=vec2<i32>(floor(p));
    let b=min(a+1,max_xy);
    let f=fract(p);
    return mix(mix(textureLoad(source,a,0),textureLoad(source,vec2<i32>(b.x,a.y),0),f.x),
        mix(textureLoad(source,vec2<i32>(a.x,b.y),0),textureLoad(source,b,0),f.x),f.y);
}
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>) {
    if gid.x>=params.width || gid.y>=params.height {return;}
    let pixel=vec2<i32>(gid.xy);
    let input=textureLoad(source,pixel,0);
    let age_limit=control(1u);
    let rate=control(0u);
    if input.a<=0.0 || rate<=0.0 || age_limit<=0.0 || control(4u)<=0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let res=vec2<f32>(f32(params.width),f32(params.height));
    let grid=max(2.0,sqrt(rate*age_limit*res.y/res.x));
    let p=(vec2<f32>(pixel)+0.5)/res.y*grid;
    let base=vec2<i32>(floor(p));
    let time=max(0.0,params.time_seconds)/age_limit;
    let current=i32(floor(time));
    let travel=clamp(control(5u)*0.01,0.02,1.35);
    let seed=u32(control(14u));
    let frequency=radians(control(2u));
    var slope=vec2<f32>(0.0);
    for (var row=-2;row<=2;row+=1) {
        for (var col=-2;col<=2;col+=1) {
            let cell=base+vec2<i32>(col,row);
            let delta=p-(vec2<f32>(cell)+0.5);
            if any(abs(delta)>vec2<f32>(travel+0.45)) {continue;}
            for (var layer=0;layer<2;layer+=1) {
                let slot=current-layer;
                let onset=f32(slot)+random_cell(cell,slot,seed);
                let age=time-onset;
                if age<=0.0 || age>=1.0 {continue;}
                let origin=vec2<f32>(cell)+vec2<f32>(random_cell(cell,slot,seed^0x937u),
                    random_cell(cell,slot,seed^0xe49u))*0.8+0.1;
                let direction=p-origin;
                let radius=length(direction);
                let front=age*travel;
                if radius<1e-5 || radius>front+0.02 {continue;}
                let ring=radius-front;
                let envelope=exp(-18.0*abs(ring))*(1.0-age)*(1.0-age);
                slope+=direction/radius * cos(ring*frequency*6.0)*envelope;
            }
        }
    }
    let strength=control(4u)*0.01;
    let refracted=sample_surface(vec2<f32>(pixel)+slope*control(3u)*strength);
    let base_color=input.rgb/input.a;
    let color=refracted.rgb/select(1.0,refracted.a,refracted.a>0.0);
    let normal=normalize(vec3<f32>(slope*strength,1.0));
    let direction=radians(control(8u));
    let elevation=radians(control(7u));
    let light=vec3<f32>(cos(direction)*cos(elevation),sin(direction)*cos(elevation),sin(elevation));
    let half_light=normalize(light+vec3<f32>(0.0,0.0,1.001));
    let shine=max(0.0,pow(max(0.0,dot(normal,half_light)),control(10u))
        -pow(max(0.0,half_light.z),control(10u)));
    let tint=vec3<f32>(control(11u),control(12u),control(13u));
    var result=select(base_color,color,refracted.a>0.0)+
        tint*shine*control(9u)*0.01*control(6u)*0.01;
    if params.hdr==0u {result=clamp(result,vec3<f32>(0.0),vec3<f32>(1.0));}
    textureStore(destination,pixel,vec4<f32>(result*input.a,input.a));
}
