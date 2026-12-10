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

fn ray_distance(offset: vec2<f32>, angle: f32) -> f32 {
    let direction = vec2<f32>(sin(angle), -cos(angle));
    return length(offset - direction * max(0.0, dot(offset, direction)));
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
        let offset = local - vec2<f32>(p(38u),p(39u))*vec2<f32>(p(2u),p(3u));
        let span = 6.28318530718 * complete;
        let mode = u32(p(4u));
        let start = radians(p(1u)) - span * select(0.0,select(0.5,1.0,mode==1u),mode!=0u);
        let at = select(atan2(offset.x,-offset.y), 0.0, all(offset==vec2<f32>(0.0)));
        let inside = fract((at-start)/6.28318530718)*6.28318530718 < span;
        let distance = min(ray_distance(offset,start),ray_distance(offset,start+span));
        alpha *= select(coverage(select(distance,-distance,inside),p(5u)),select(1.0,0.0,inside),p(5u)==0.0);
    }
    textureStore(destination, pixel, input * select(0.0, alpha / max(input.a, 1e-30), input.a > 0.0));
}
