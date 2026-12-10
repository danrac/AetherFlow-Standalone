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

fn sample_pixel(pixel: vec2<i32>, last: vec2<i32>, repeat_edge: bool) -> vec4<f32> {
    if !repeat_edge && (any(pixel < vec2<i32>(0)) || any(pixel > last)) {
        return vec4<f32>(0.0);
    }
    return textureLoad(source, clamp(pixel, vec2<i32>(0), last), 0);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height {
        return;
    }
    let pixel = vec2<i32>(gid.xy);
    let original = textureLoad(source, pixel, 0);
    let blurriness = params.values[0].x;
    let dimensions = u32(params.values[0].y);
    let horizontal = params.stage_index == 0u;
    if blurriness == 0.0 || (dimensions == 1u && !horizontal) || (dimensions == 2u && horizontal) {
        textureStore(destination, pixel, original);
        return;
    }
    let repeat_edge = params.values[0].z == 1.0;
    let axis = select(vec2<i32>(0, 1), vec2<i32>(1, 0), horizontal);
    let last = vec2<i32>(i32(params.width) - 1, i32(params.height) - 1);
    let sigma = 0.5 * blurriness;
    // At sigma below 0.05 all off-center weights underflow in f32.
    if sigma < 0.05 {
        textureStore(destination, pixel, original);
        return;
    }
    let radius = min(i32(ceil(3.0 * sigma)), 75);
    // Recurrence for exp(-i² / 2σ²), using two exponentials per output
    // pixel regardless of radius. Symmetric offsets share the same weight.
    let first_step = exp(-0.5 / (sigma * sigma));
    let step_multiplier = first_step * first_step;
    var weight = 1.0;
    var step = first_step;
    var normalization = 1.0;
    var sum = original;
    for (var i = 1; i <= radius; i += 1) {
        weight *= step;
        step *= step_multiplier;
        let offset = axis * i;
        sum += weight * (sample_pixel(pixel + offset, last, repeat_edge)
            + sample_pixel(pixel - offset, last, repeat_edge));
        normalization += 2.0 * weight;
    }
    textureStore(destination, pixel, sum / normalization);
}
