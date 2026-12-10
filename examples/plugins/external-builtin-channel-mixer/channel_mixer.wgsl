// Fixed `rgba32f-effect.v1` compute ABI.
// binding 0: sampled RGBA32F input; 1: RGBA32F storage output; 2: uniform.
// Uniform: u32(width, height, hdr, parameter_count), f32(time), u32(stage, pad, pad),
// followed by 64 vec4<f32> parameter slots in manifest order.
struct EffectParams {
    header: vec4<u32>,
    time_seconds: f32,
    stage_index: u32,
    pad0: u32,
    pad1: u32,
    values: array<vec4<f32>, 64>,
}

@group(0) @binding(0) var input_image: texture_2d<f32>;
@group(0) @binding(1) var output_image: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> effect: EffectParams;

fn parameter(index: u32) -> f32 {
    return effect.values[index / 4u][index % 4u];
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= effect.header.x || gid.y >= effect.header.y {
        return;
    }
    let pos = vec2<i32>(gid.xy);
    let source = textureLoad(input_image, pos, 0);
    let red = source.r * parameter(0u) * 0.01
        + source.g * parameter(1u) * 0.01
        + source.b * parameter(2u) * 0.01
        + source.a * parameter(3u) * 0.01;
    let green = source.r * parameter(4u) * 0.01
        + source.g * parameter(5u) * 0.01
        + source.b * parameter(6u) * 0.01
        + source.a * parameter(7u) * 0.01;
    let blue = source.r * parameter(8u) * 0.01
        + source.g * parameter(9u) * 0.01
        + source.b * parameter(10u) * 0.01
        + source.a * parameter(11u) * 0.01;
    var mixed = vec3<f32>(red, green, blue);
    if parameter(12u) >= 0.5 {
        mixed = vec3<f32>(red);
    }
    textureStore(output_image, pos, vec4<f32>(mixed, source.a));
}
