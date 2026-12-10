struct EffectUniforms {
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
@group(0) @binding(0) var input_texture: texture_2d<f32>;
@group(0) @binding(1) var output_texture: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> uniforms: EffectUniforms;

fn parameter(index: u32) -> f32 {
    return uniforms.values[index / 4u][index % 4u];
}
fn bounded(value: f32, alpha: f32) -> f32 {
    if uniforms.hdr != 0u { return value; }
    return clamp(value, 0.0, alpha);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= uniforms.width || id.y >= uniforms.height { return; }
    let position = vec2<i32>(id.xy);
    let pixel = textureLoad(input_texture, position, 0);
    var rgb = pixel.rgb;
    let alpha = pixel.a;
    let amount = parameter(0u);
    let luminance = pixel.r * 0.2126 + pixel.g * 0.7152 + pixel.b * 0.0722;
    let normalized_luminance = luminance / max(alpha, 1.1920928955078125e-7);
    let red = parameter(1u) * alpha + (parameter(4u) - parameter(1u)) * alpha * normalized_luminance;
    let green = parameter(2u) * alpha + (parameter(5u) - parameter(2u)) * alpha * normalized_luminance;
    let blue = parameter(3u) * alpha + (parameter(6u) - parameter(3u)) * alpha * normalized_luminance;
    rgb = vec3<f32>(bounded(pixel.r * (1.0 - amount) + red * amount, alpha), bounded(pixel.g * (1.0 - amount) + green * amount, alpha), bounded(pixel.b * (1.0 - amount) + blue * amount, alpha));
    textureStore(output_texture, position, vec4<f32>(rgb, alpha));
}
