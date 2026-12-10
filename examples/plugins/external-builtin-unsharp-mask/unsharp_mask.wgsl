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

@group(0) @binding(3) var original: texture_2d<f32>;

fn read_clamped(point: vec2<i32>) -> vec4<f32> {
    let last = vec2<i32>(i32(params.width)-1, i32(params.height)-1);
    return textureLoad(source, clamp(point, vec2<i32>(0), last), 0);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(original, pixel, 0);
    let strength = params.values[0].x * 0.01;
    if strength == 0.0 {
        textureStore(destination, pixel, input);
        return;
    }
    let horizontal = params.stage_index == 0u;
    let sigma = params.values[0].y;
    let cutoff = params.values[0].z / 255.0;
    let axis = select(vec2<i32>(0, 1), vec2<i32>(1, 0), horizontal);
    let radius = i32(ceil(3.0*sigma));
    let first_step = exp(-0.5/(sigma*sigma));
    let step_factor = first_step*first_step;
    var step = first_step;
    var weight = 1.0;
    var total_weight = 1.0;
    var sum = textureLoad(source, pixel, 0);
    for (var i = 1; i <= radius; i++) {
        weight *= step;
        step *= step_factor;
        let offset = axis*i;
        sum += weight * (read_clamped(pixel+offset) + read_clamped(pixel-offset));
        total_weight += weight*2.0;
    }
    let blurred = sum/total_weight;
    if horizontal {
        textureStore(destination, pixel, blurred);
    } else {
        let detail = input.rgb-blurred.rgb;
        var rgb = max(vec3<f32>(0.0), input.rgb+select(vec3<f32>(0.0), detail*strength, abs(detail)>=vec3<f32>(cutoff)));
        if params.hdr == 0u { rgb = min(rgb, vec3<f32>(input.a)); }
        textureStore(destination, pixel, vec4<f32>(select(vec3<f32>(0.0), rgb, input.a>0.0), input.a));
    }
}
