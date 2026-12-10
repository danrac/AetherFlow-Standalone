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

fn turn(a: f32) -> mat2x2<f32> {
    let c=cos(a);
    let s=sin(a);
    return mat2x2<f32>(vec2<f32>(c,s),vec2<f32>(-s,c));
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
    let anchor=extent*vec2<f32>(control(0u),control(1u));
    let position=extent*vec2<f32>(control(2u),control(3u));
    let scale=vec2<f32>(select(control(6u),control(5u),control(4u)>0.5),control(5u))*0.01;
    let skew=control(7u);
    let rotation=control(9u);
    let opacity=control(10u)*0.01;
    if all(anchor==position) && all(scale==vec2<f32>(1.0)) && skew==0.0 && rotation==0.0 {
        textureStore(destination,pixel,input*opacity);
        return;
    }
    if any(abs(scale)<vec2<f32>(1e-6)) || opacity==0.0 {
        textureStore(destination,pixel,vec4<f32>(0.0));
        return;
    }
    let skew_axis=control(8u)*0.01745329252;
    let skew_frame=turn(skew_axis)*(local-position);
    let skew_removed=vec2<f32>(skew_frame.x,skew_frame.y-tan(skew*0.01745329252)*skew_frame.x);
    let delta=turn(-rotation*0.01745329252)*(turn(-skew_axis)*skew_removed);
    let mapped=anchor+delta/scale;
    var color=vec4<f32>(0.0);
    if all(mapped>=vec2<f32>(0.0)) && all(mapped<extent) {
        color=sample_clamped(pixel_f+output_basis*(mapped-local));
    }
    textureStore(destination,pixel,color*opacity);
}
