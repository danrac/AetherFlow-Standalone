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

fn sample_local(mapped: vec2<f32>,local: vec2<f32>,pixel: vec2<f32>,extent: vec2<f32>,basis: mat2x2<f32>) -> vec4<f32> {
    if any(mapped<vec2<f32>(0.0)) || any(mapped>=extent) { return vec4<f32>(0.0); }
    return sample_clamped(pixel+basis*(mapped-local));
}

fn bulge_point(local: vec2<f32>,center: vec2<f32>,radii: vec2<f32>,extent: vec2<f32>) -> vec2<f32> {
    let delta=local-center;
    let normalized=delta/radii;
    let d2=dot(normalized,normalized);
    if d2>=1.0 { return local; }
    let taper=1.0+control(5u)*0.03;
    var amount=0.5*control(4u)*pow(1.0-d2,taper);
    if control(7u)>0.5 {
        let edge=min(local-0.5,extent-local-0.5);
        let width=max(1.0,min(extent.x,extent.y)*0.1);
        amount*=clamp(min(edge.x,edge.y)/width,0.0,1.0);
    }
    return local-delta*amount;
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
    let radii=vec2<f32>(control(0u),control(1u));
    if min(radii.x,radii.y)<=0.0 || control(4u)==0.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let center=extent*vec2<f32>(control(2u),control(3u));
    if control(6u)==0.0 {
        let mapped=bulge_point(local,center,radii,extent);
        textureStore(destination,pixel,sample_local(mapped,local,pixel_f,extent,output_basis));
        return;
    }
    var sum=vec4<f32>(0.0);
    for (var y=0; y<2; y++) {
        for (var x=0; x<2; x++) {
            let tap=(vec2<f32>(f32(x),f32(y))-0.5)*0.5;
            let mapped=bulge_point(local+basis*tap,center,radii,extent);
            sum+=sample_local(mapped,local,pixel_f,extent,output_basis);
        }
    }
    textureStore(destination,pixel,sum*0.25);
}
