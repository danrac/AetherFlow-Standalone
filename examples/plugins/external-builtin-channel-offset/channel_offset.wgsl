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

fn phase_shift(value: f32, shift: f32, mode: u32) -> f32 {
    let shifted = value + shift;
    if shift == 0.0 || shifted <= 1.0 { return shifted; }
    if mode == 1u { return max(0.0, 2.0 - shifted); }
    if mode == 2u { return select(0.0, 1.0, shifted >= 1.5); }
    return fract(shifted);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    if input.a <= 0.0 {
        textureStore(destination, pixel, vec4<f32>(0.0));
        return;
    }
    let rgb = input.rgb / input.a;
    let shift = fract(vec3<f32>(control(0u), control(1u), control(2u)) / 360.0);
    let mode = u32(control(3u));
    var output = vec3<f32>(phase_shift(rgb.r, shift.r, mode),
        phase_shift(rgb.g, shift.g, mode), phase_shift(rgb.b, shift.b, mode));
    if params.hdr == 0u {
        output = clamp(output, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
