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

fn sample_clamped(position: vec2<f32>) -> vec4<f32> {
    let hi = vec2<i32>(i32(params.width)-1, i32(params.height)-1);
    let position_clamped = clamp(position, vec2<f32>(0.0), vec2<f32>(hi));
    let corner = vec2<i32>(floor(position_clamped));
    let adjacent = min(corner + vec2<i32>(1), hi);
    let f = fract(position_clamped);
    let top = mix(textureLoad(source, corner, 0),
        textureLoad(source, vec2<i32>(adjacent.x, corner.y), 0), f.x);
    let bottom = mix(textureLoad(source, vec2<i32>(corner.x, adjacent.y), 0),
        textureLoad(source, adjacent, 0), f.x);
    return mix(top, bottom, f.y);
}

fn wave_distance(delta:vec2<f32>,radius:f32,rotation:f32,sides:f32,star:bool,depth:f32) -> f32 {
    let r=length(delta);
    if radius<=1e-5 || r<=1e-6 || (sides>=64.0 && !star) { return r-radius; }
    let sector=6.28318530718/sides;
    let offset=(fract((atan2(delta.y,delta.x)-rotation)/sector+0.5)-0.5)*sector;
    let half=sector*0.5;
    if !star { return r*cos(offset)-radius*cos(half); }
    let a=vec2<f32>(radius,0.0);
    let b=vec2<f32>(cos(half),sin(half))*radius*(1.0-depth);
    let point=vec2<f32>(cos(offset),sin(abs(offset)))*r;
    let edge=b-a;
    let nearest=a+edge*clamp(dot(point-a,edge)/max(1e-12,dot(edge,edge)),0.0,1.0);
    let side=select(-1.0,1.0,edge.x*(point.y-a.y)-edge.y*(point.x-a.x)<=0.0);
    return length(point-nearest)*side;
}

fn stroke_profile(mode:u32,u:f32) -> f32 {
    switch mode {
        case 1u: { return (1.0-u)*0.5; }
        case 2u: { return (1.0+u)*0.5; }
        case 3u: { return 1.0-abs(u); }
        case 4u: { return max(0.0,cos(u*1.57079632679)); }
        case 5u: { return 1.0+min(0.0,u); }
        case 6u: { return 1.0-max(0.0,u); }
        default: { return 1.0; }
    }
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let basis = mat2x2<f32>(
        vec2<f32>(control(32u), control(33u)),
        vec2<f32>(control(34u), control(35u))
    );
    let extent = vec2<f32>(control(38u), control(39u));
    let pixel_f = vec2<f32>(gid.xy);
    let local = basis * pixel_f + vec2<f32>(control(36u), control(37u)) + vec2<f32>(0.5);
    let det = determinant(basis);
    if abs(det) < 1e-12 {
        textureStore(destination, pixel, input);
        return;
    }
    let output_basis = mat2x2<f32>(
        vec2<f32>(basis[1].y, -basis[0].y),
        vec2<f32>(-basis[1].x, basis[0].x)
    ) * (1.0 / det);
    let time=params.time_seconds;
    let opacity=control(17u)*0.01;
    if time<0.0 || opacity==0.0 || input.a<=0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let frequency=control(5u);
    let lifespan=control(11u);
    let count=u32(clamp(ceil(lifespan*frequency)+1.0,1.0,16.0));
    let latest=floor(time*frequency);
    let aa=max(1e-6,0.5*(length(basis[0])+length(basis[1])));
    let center=extent*vec2<f32>(control(0u),control(1u));
    let heading=radians(control(8u));
    let velocity=vec2<f32>(sin(heading),-cos(heading))*control(9u);
    let turn=radians(control(7u));
    let spin=radians(control(10u));
    let sides=control(2u);
    let star=control(3u)>0.5;
    let depth=control(4u);
    let rgb=vec3<f32>(control(14u),control(15u),control(16u));
    var coverage=0.0;
    for (var i=0u;i<count;i++) {
        let index=latest-f32(i);
        let age=time-index/frequency;
        if index<0.0 || age<0.0 || age>=lifespan { continue; }
        var origin=center+velocity*age;
        if control(12u)>0.5 { origin=extent*(1.0-abs(1.0-2.0*fract(origin/(2.0*extent)))); }
        let delta=local-origin;
        let radius=control(6u)*age;
        let width=mix(control(20u),control(21u),age/lifespan)*0.5;
        if width<=0.0 { continue; }
        let distance=wave_distance(delta,radius,turn+age*spin,sides,star,depth);
        let band=clamp((width-abs(distance))/aa+0.5,0.0,1.0);
        if band<=0.0 { continue; }
        let fi=select(1.0,clamp(age/max(1e-6,control(18u)),0.0,1.0),control(18u)>0.0);
        let fo=select(1.0,clamp((lifespan-age)/max(1e-6,control(19u)),0.0,1.0),control(19u)>0.0);
        let weight=band*stroke_profile(u32(control(13u)),clamp(distance/width,-1.0,1.0))*fi*fo*opacity;
        coverage+=weight*(1.0-coverage);
    }
    textureStore(destination,pixel,vec4<f32>(mix(input.rgb,rgb*input.a,coverage),input.a));
}
