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

fn sample_tap(tap: vec2<f32>,extent: vec2<f32>,local: vec2<f32>,pixel: vec2<f32>, transform: mat2x2<f32>) -> vec4<f32> {
    let wrapped=fract((tap+0.5)/extent)*extent;
    return sample_clamped(pixel+transform*(wrapped-local));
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
    let shift=extent*(vec2<f32>(control(0u),control(1u))-0.5);
    if all(shift==vec2<f32>(0.0)) || control(2u)>=100.0 {
        textureStore(destination,pixel,input);
        return;
    }
    let mapped=fract((local-shift)/extent)*extent;
    // Bilinear taps wrap individually so the first and last texels blend at
    // the seam rather than smearing the nearest edge.
    let base=floor(mapped-0.5);
    let f=fract(mapped-0.5);
    let a=sample_tap(base,extent,local,pixel_f,output_basis);
    let b=sample_tap(base+vec2<f32>(1.0,0.0),extent,local,pixel_f,output_basis);
    let c=sample_tap(base+vec2<f32>(0.0,1.0),extent,local,pixel_f,output_basis);
    let d=sample_tap(base+vec2<f32>(1.0,1.0),extent,local,pixel_f,output_basis);
    let shifted=mix(mix(a,b,f.x),mix(c,d,f.x),f.y);
    textureStore(destination,pixel,mix(shifted,input,control(2u)*0.01));
}
