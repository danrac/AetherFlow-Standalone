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

fn read_bend(px:vec2<f32>,mapped:vec2<f32>,local:vec2<f32>,bounds:vec2<f32>,basis:mat2x2<f32>) -> vec4<f32> {
    if any(mapped<vec2<f32>(0.0)) || any(mapped>=bounds) { return vec4<f32>(0.0); }
    return sample_clamped(px+basis*(mapped-local));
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
    let angle=control(0u)*0.01745329252;
    let start=extent*vec2<f32>(control(1u),control(2u));
    let end=extent*vec2<f32>(control(3u),control(4u));
    let axis=end-start;
    let span=length(axis);
    if span<1e-6 || abs(angle)<1e-5 {
        textureStore(destination,pixel,input);
        return;
    }
    let tangent=axis/span;
    let normal=sign(angle)*vec2<f32>(-tangent.y,tangent.x);
    let beta=abs(angle);
    let radius=span/beta;
    let offset=local-start;
    let xy=vec2<f32>(dot(offset,tangent),dot(offset,normal));
    let keep_length=control(6u)>0.5;
    let turn=vec2<f32>(cos(beta),sin(beta));
    let arc_end=radius*vec2<f32>(turn.y,1.0-turn.x);
    let delta=xy-arc_end;
    let after=dot(delta,turn);
    var color=vec4<f32>(0.0);
    if after>=0.0 {
        let across=dot(delta,vec2<f32>(-turn.y,turn.x));
        let along=select(span,max(0.0,radius-across)*beta,keep_length)+after;
        color=read_bend(pixel_f,start+tangent*along+normal*across,local,extent,output_basis);
    }
    if color.a<=0.0001 {
        let radial=vec2<f32>(xy.x,radius-xy.y);
        let theta=atan2(radial.x,radial.y);
        if theta>=0.0 && theta<=beta {
            let ring=length(radial);
            let along=select(radius,ring,keep_length)*theta;
            color=read_bend(pixel_f,start+tangent*along+normal*(radius-ring),local,extent,output_basis);
        }
    }
    if color.a<=0.0001 && xy.x<0.0 && control(5u)>0.5 { color=input; }
    textureStore(destination,pixel,color);
}
