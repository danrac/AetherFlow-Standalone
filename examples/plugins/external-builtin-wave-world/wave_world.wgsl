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

fn wave(position:vec2<f32>,time:f32,origin:vec2<f32>,amplitude:f32,ratio:f32)->f32 {
    let radius=length((position-origin)*vec2<f32>(ratio,1.0));
    let shifted=time*control(4u)-radius;
    let front=smoothstep(0.0,0.04,shifted);
    return amplitude*front*sin(shifted*control(14u)*6.2831853)*exp(-control(5u)*radius*5.0);
}
fn height_at(uv:vec2<f32>,time:f32,ratio:f32)->f32 {
    let a=vec2<f32>(control(8u),control(9u));
    let b=vec2<f32>(control(11u),control(12u));
    let first=control(10u);
    let second=control(13u);
    var out=wave(uv,time,a,first,ratio)+wave(uv,time,b,second,ratio);
    if control(7u)>0.5 {
        out+=0.4*(wave(uv,time,vec2<f32>(-a.x,a.y),first,ratio)+
            wave(uv,time,vec2<f32>(2.0-a.x,a.y),first,ratio)+
            wave(uv,time,vec2<f32>(a.x,-a.y),first,ratio)+
            wave(uv,time,vec2<f32>(a.x,2.0-a.y),first,ratio));
        out+=0.4*(wave(uv,time,vec2<f32>(-b.x,b.y),second,ratio)+
            wave(uv,time,vec2<f32>(2.0-b.x,b.y),second,ratio)+
            wave(uv,time,vec2<f32>(b.x,-b.y),second,ratio)+
            wave(uv,time,vec2<f32>(b.x,2.0-b.y),second,ratio));
    }
    return out;
}
@compute @workgroup_size(8,8,1)
fn main(@builtin(global_invocation_id) gid:vec3<u32>) {
    if gid.x>=params.width || gid.y>=params.height {return;}
    let p=vec2<i32>(gid.xy);
    let extent=vec2<f32>(f32(params.width), f32(params.height));
    let uv=(vec2<f32>(gid.xy)+0.5)/extent;
    let time=max(0.0,params.time_seconds+control(6u));
    let ratio=extent.x/extent.y;
    let full_height=height_at(uv,time,ratio);
    if control(0u)>0.5 {
        let level=clamp(control(1u)+full_height*control(2u),0.0,1.0);
        let gamma=pow(level,1.0/control(3u));
        let alpha=select(1.0,0.0,control(15u)>0.5 && abs(full_height)<1e-5)*control(19u)*0.01;
        textureStore(destination,p,vec4<f32>(vec3<f32>(gamma*alpha),alpha));
        return;
    }

    // Diagnostic height contours over a 2D grid. Rotation is around the
    // grid center; it does not change the underlying wave simulation.
    let theta=radians(control(17u));
    let q=uv-0.5;
    let rotated=vec2<f32>(q.x*cos(theta)-q.y*sin(theta),q.x*sin(theta)+q.y*cos(theta))+0.5;
    let grid_uv=rotated*control(16u);
    let cell=abs(fract(grid_uv+0.5)-0.5);
    let antialias=max(control(16u)/extent.y,0.001);
    let lines=1.0-smoothstep(0.0,antialias,min(cell.x,cell.y));
    let z=full_height*control(18u);
    let contour_phase=abs(fract(z*6.0+0.5)-0.5);
    let contour=select(0.0,1.0-smoothstep(0.0,0.10,contour_phase),abs(z)>0.001);
    let alpha=control(19u)*0.01;
    let color=mix(vec3<f32>(0.025,0.035,0.045),vec3<f32>(0.15,0.65,0.8),max(lines*0.55,contour));
    textureStore(destination,p,vec4<f32>(color*alpha,alpha));
}
