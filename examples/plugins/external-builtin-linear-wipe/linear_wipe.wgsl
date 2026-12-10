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
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn p(index: u32) -> f32 {
    return params.values[index / 4u][index % 4u];
}


fn coverage(distance: f32, feather: f32) -> f32 {
    if feather <= 0.0 { return select(0.0, 1.0, distance >= 0.0); }
    return smoothstep(-0.5*feather, 0.5*feather, distance);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    var alpha = input.a;
    let local = mat2x2<f32>(vec2<f32>(p(32u),p(33u)),vec2<f32>(p(34u),p(35u)))
        * vec2<f32>(gid.xy) + vec2<f32>(p(36u),p(37u)) + vec2<f32>(0.5);

    let complete = p(0u)*0.01;
    if complete >= 1.0 { alpha = 0.0; }
    else if complete > 0.0 {
        let dir = vec2<f32>(sin(radians(p(1u))),-cos(radians(p(1u))));
        let extent = vec2<f32>(p(38u),p(39u));
        let span = dot(abs(dir), extent);
        let edge = (complete-0.5) * (span+p(2u));
        alpha *= coverage(dot(local-0.5*extent,dir)-edge,p(2u));
    }
    textureStore(destination, pixel, input * select(0.0, alpha / max(input.a, 1e-30), input.a > 0.0));
}
