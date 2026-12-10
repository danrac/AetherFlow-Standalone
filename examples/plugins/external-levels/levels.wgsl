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

const MAX_F32: f32 = 3.402823e38;

fn parameter(index: u32) -> f32 {
    return effect.values[index / 4u][index % 4u];
}

fn finite_f32(value: f32) -> f32 {
    if (value != value) {
        return 0.0;
    }
    if (value > MAX_F32) {
        return MAX_F32;
    }
    if (value < -MAX_F32) {
        return -MAX_F32;
    }
    return value;
}

fn is_identity(base: u32) -> bool {
    return parameter(base) == 0.0
        && parameter(base + 1u) == 1.0
        && parameter(base + 2u) == 1.0
        && parameter(base + 3u) == 0.0
        && parameter(base + 4u) == 1.0
        && parameter(base + 5u) == 1.0
        && parameter(base + 6u) == 1.0;
}

fn map_level(value: f32, base: u32) -> f32 {
    if (is_identity(base)) {
        return value;
    }
    let input_black = parameter(base);
    let input_white = parameter(base + 1u);
    let gamma = parameter(base + 2u);
    let output_black = parameter(base + 3u);
    let output_white = parameter(base + 4u);
    let clip_black = parameter(base + 5u) == 1.0;
    let clip_white = parameter(base + 6u) == 1.0;

    var normalized: f32;
    if (input_black == input_white) {
        normalized = select(0.0, 1.0, value >= input_white);
    } else {
        normalized = (value - input_black) / (input_white - input_black);
    }
    if (clip_black && normalized < 0.0) {
        normalized = 0.0;
    }
    if (clip_white && normalized > 1.0) {
        normalized = 1.0;
    }

    let output_delta = output_white - output_black;
    if (output_delta == 0.0) {
        return output_black;
    }

    let exponent = 1.0 / gamma;
    let magnitude = pow(abs(normalized), exponent);
    if (magnitude != magnitude || magnitude > MAX_F32) {
        let direction = output_delta * normalized;
        return select(MAX_F32, -MAX_F32, direction < 0.0);
    }
    let curved = select(magnitude, -magnitude, normalized < 0.0);
    return output_black + output_delta * curved;
}

fn pixel_identity() -> bool {
    return is_identity(0u) && is_identity(7u) && is_identity(14u)
        && is_identity(21u) && is_identity(28u);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let width = effect.header.x;
    let height = effect.header.y;
    if (gid.x >= width || gid.y >= height) {
        return;
    }

    let coordinate = vec2<i32>(gid.xy);
    let source = textureLoad(input_image, coordinate, 0);
    // Preserve the worker's byte-identity behavior, including transparent RGB
    // storage and signed zero, whenever all 35 controls are at their defaults.
    if (pixel_identity()) {
        textureStore(output_image, coordinate, source);
        return;
    }

    let alpha = source.a;
    var straight = vec3<f32>(0.0);
    if (alpha > 0.0) {
        straight = source.rgb / alpha;
    }
    let master = vec3<f32>(
        map_level(straight.r, 0u),
        map_level(straight.g, 0u),
        map_level(straight.b, 0u),
    );
    straight = vec3<f32>(
        map_level(master.r, 7u),
        map_level(master.g, 14u),
        map_level(master.b, 21u),
    );
    let output_alpha = clamp(map_level(alpha, 28u), 0.0, 1.0);

    if (effect.header.z == 0u) {
        straight = clamp(straight, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    let output = vec4<f32>(
        finite_f32(straight.r * output_alpha),
        finite_f32(straight.g * output_alpha),
        finite_f32(straight.b * output_alpha),
        finite_f32(output_alpha),
    );
    textureStore(output_image, coordinate, output);
}
