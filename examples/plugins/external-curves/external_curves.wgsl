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

const FLOAT_EPSILON: f32 = 2.220446049250313e-16;

fn parameter(index: u32) -> f32 {
    return uniforms.values[index / 4u][index % 4u];
}

fn bounded(value: f32, alpha: f32) -> f32 {
    if uniforms.hdr != 0u { return value; }
    return clamp(value, 0.0, alpha);
}

// The original five-point RGB curve has fixed quarter stops. A zero editable
// point count retains this curve for Master; the other channels remain identity.
fn legacy_curve(x_value: f32) -> f32 {
    let x = clamp(x_value, 0.0, 1.0) * 4.0;
    let segment = min(u32(floor(x)), 3u);
    let low = parameter(1u + segment);
    let high = parameter(2u + segment);
    return low + (high - low) * (x - f32(segment));
}

fn count_index(channel: u32) -> u32 {
    switch channel {
        case 0u: { return 6u; }
        case 1u: { return 23u; }
        case 2u: { return 40u; }
        case 3u: { return 57u; }
        default: { return 74u; }
    }
}

fn point_index(channel: u32) -> u32 {
    switch channel {
        case 0u: { return 7u; }
        case 1u: { return 24u; }
        case 2u: { return 41u; }
        case 3u: { return 58u; }
        default: { return 75u; }
    }
}

fn start_y_index(channel: u32) -> u32 {
    switch channel {
        case 0u: { return 91u; }
        case 1u: { return 93u; }
        case 2u: { return 95u; }
        case 3u: { return 97u; }
        default: { return 99u; }
    }
}

fn end_y_index(channel: u32) -> u32 {
    switch channel {
        case 0u: { return 92u; }
        case 1u: { return 94u; }
        case 2u: { return 96u; }
        case 3u: { return 98u; }
        default: { return 100u; }
    }
}

fn editable_point(channel: u32, index: u32, count: u32) -> vec2<f32> {
    if index == 0u {
        return vec2<f32>(0.0, parameter(start_y_index(channel)));
    }
    if index + 1u == count {
        return vec2<f32>(1.0, parameter(end_y_index(channel)));
    }
    let first_value_index = point_index(channel) + 2u * (index - 1u);
    return vec2<f32>(
        parameter(first_value_index),
        parameter(first_value_index + 1u),
    );
}

fn interpolate(left: vec2<f32>, right: vec2<f32>, x: f32) -> f32 {
    let width = right.x - left.x;
    if abs(width) <= FLOAT_EPSILON { return right.y; }
    let amount = (x - left.x) / width;
    return left.y + (right.y - left.y) * amount;
}

fn channel_curve(x: f32, channel: u32) -> f32 {
    let count_value = max(parameter(count_index(channel)), 0.0);
    let count = min(u32(count_value), 10u);
    if count == 0u {
        if channel == 0u { return legacy_curve(x); }
        return x;
    }
    if count < 2u { return x; }

    var left = editable_point(channel, 0u, count);
    for (var index = 1u; index < 10u; index += 1u) {
        if index >= count { break; }
        let right = editable_point(channel, index, count);
        if x <= right.x { return interpolate(left, right, x); }
        left = right;
    }
    let previous = editable_point(channel, count - 2u, count);
    return interpolate(previous, left, x);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= uniforms.width || id.y >= uniforms.height { return; }
    let position = vec2<i32>(id.xy);
    let pixel = textureLoad(input_texture, position, 0);
    let amount = parameter(0u);
    let alpha = pixel.a;

    let extended = parameter(6u) > 0.0
        || parameter(23u) > 0.0
        || parameter(40u) > 0.0
        || parameter(57u) > 0.0
        || parameter(74u) > 0.0;
    if !extended {
        var rgb = pixel.rgb;
        for (var channel = 0u; channel < 3u; channel += 1u) {
            let straight = clamp(pixel[channel] / max(alpha, FLOAT_EPSILON), 0.0, 1.0);
            let mapped = legacy_curve(straight) * alpha;
            rgb[channel] = bounded(pixel[channel] * (1.0 - amount) + mapped * amount, alpha);
        }
        textureStore(output_texture, position, vec4<f32>(rgb, alpha));
        return;
    }

    var straight = vec3<f32>(0.0);
    if alpha > FLOAT_EPSILON { straight = pixel.rgb / alpha; }
    let master = vec3<f32>(
        channel_curve(straight.r, 0u),
        channel_curve(straight.g, 0u),
        channel_curve(straight.b, 0u),
    );
    let mapped_rgb = vec3<f32>(
        channel_curve(master.r, 1u),
        channel_curve(master.g, 2u),
        channel_curve(master.b, 3u),
    );
    let mapped_alpha = channel_curve(alpha, 4u);
    let output_alpha = alpha * (1.0 - amount) + mapped_alpha * amount;
    let output_rgb = vec3<f32>(
        bounded((straight.r * (1.0 - amount) + mapped_rgb.r * amount) * output_alpha, output_alpha),
        bounded((straight.g * (1.0 - amount) + mapped_rgb.g * amount) * output_alpha, output_alpha),
        bounded((straight.b * (1.0 - amount) + mapped_rgb.b * amount) * output_alpha, output_alpha),
    );
    let final_alpha = select(clamp(output_alpha, 0.0, 1.0), output_alpha, uniforms.hdr != 0u);
    textureStore(output_texture, position, vec4<f32>(output_rgb, final_alpha));
}
