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
const TAU_DEGREES: f32 = 360.0;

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

fn positive_mod(value: f32, modulus: f32) -> f32 {
    return value - floor(value / modulus) * modulus;
}

fn identity_controls() -> bool {
    if (parameter(0u) != 0.0 || parameter(1u) != 0.0
        || parameter(2u) != 0.0 || parameter(45u) != 0.0) {
        return false;
    }
    for (var group = 0u; group < 6u; group += 1u) {
        let base = 3u + group * 7u;
        if (parameter(base) != 0.0 || parameter(base + 1u) != 0.0
            || parameter(base + 2u) != 0.0) {
            return false;
        }
    }
    return true;
}

fn source_hsl(rgb: vec3<f32>) -> vec3<f32> {
    let high = max(rgb.r, max(rgb.g, rgb.b));
    let low = min(rgb.r, min(rgb.g, rgb.b));
    let delta = high - low;
    let lightness = (high + low) * 0.5;
    if (delta == 0.0) {
        return vec3<f32>(0.0, 0.0, lightness);
    }
    let saturation = delta / (1.0 - abs(2.0 * lightness - 1.0));
    var hue: f32;
    if (high == rgb.r) {
        hue = 60.0 * positive_mod((rgb.g - rgb.b) / delta, 6.0);
    } else if (high == rgb.g) {
        hue = 60.0 * ((rgb.b - rgb.r) / delta + 2.0);
    } else {
        hue = 60.0 * ((rgb.r - rgb.g) / delta + 4.0);
    }
    return vec3<f32>(positive_mod(hue, TAU_DEGREES), saturation, lightness);
}

fn rgb_from_hsl(hue_degrees: f32, saturation: f32, lightness: f32) -> vec3<f32> {
    let hue = positive_mod(hue_degrees, TAU_DEGREES);
    let chroma = (1.0 - abs(2.0 * lightness - 1.0)) * saturation;
    let sector = hue / 60.0;
    let x = chroma * (1.0 - abs(positive_mod(sector, 2.0) - 1.0));
    var chromatic: vec3<f32>;
    if (sector < 1.0) {
        chromatic = vec3<f32>(chroma, x, 0.0);
    } else if (sector < 2.0) {
        chromatic = vec3<f32>(x, chroma, 0.0);
    } else if (sector < 3.0) {
        chromatic = vec3<f32>(0.0, chroma, x);
    } else if (sector < 4.0) {
        chromatic = vec3<f32>(0.0, x, chroma);
    } else if (sector < 5.0) {
        chromatic = vec3<f32>(x, 0.0, chroma);
    } else {
        chromatic = vec3<f32>(chroma, 0.0, x);
    }
    let offset = lightness - chroma * 0.5;
    return chromatic + vec3<f32>(offset);
}

fn adjust_channel(value: f32, amount: f32) -> f32 {
    if (amount < 0.0) {
        return value * (1.0 + amount / 100.0);
    }
    return value + (1.0 - value) * amount / 100.0;
}

fn range_weight(hue: f32, base: u32) -> f32 {
    let center = parameter(base + 3u);
    let width = parameter(base + 4u);
    let feather_left = parameter(base + 5u);
    let feather_right = parameter(base + 6u);
    let delta = positive_mod(hue - center + 180.0, TAU_DEGREES) - 180.0;
    if (width >= TAU_DEGREES) {
        return 1.0;
    }
    let half = width * 0.5;
    if (delta >= -half && delta <= half) {
        return 1.0;
    }
    if (delta < -half && feather_left > 0.0) {
        let outer = half + feather_left;
        if (delta > -outer) {
            return (delta + outer) / feather_left;
        }
    }
    if (delta > half && feather_right > 0.0) {
        let outer = half + feather_right;
        if (delta < outer) {
            return (outer - delta) / feather_right;
        }
    }
    return 0.0;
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
    // Keep exact input bits for a default effect, including transparent RGB.
    if (identity_controls()) {
        textureStore(output_image, coordinate, source);
        return;
    }

    let alpha = source.a;
    if (alpha == 0.0) {
        textureStore(output_image, coordinate, vec4<f32>(0.0, 0.0, 0.0, alpha));
        return;
    }

    var straight = source.rgb / alpha;
    let hdr = effect.header.z != 0u;
    var offset = 0.0;
    var scale = 1.0;
    if (hdr) {
        offset = min(0.0, min(straight.r, min(straight.g, straight.b)));
        scale = max(1.0, max(straight.r - offset,
            max(straight.g - offset, straight.b - offset)));
        straight = (straight - vec3<f32>(offset)) / scale;
    } else {
        straight = clamp(straight, vec3<f32>(0.0), vec3<f32>(1.0));
    }

    let is_achromatic = max(straight.r, max(straight.g, straight.b))
        == min(straight.r, min(straight.g, straight.b));
    let original = source_hsl(straight);
    var hue = original.x;
    var saturation = original.y;
    var lightness = original.z;

    if (parameter(45u) == 1.0) {
        hue = positive_mod(parameter(46u), TAU_DEGREES);
        saturation = parameter(47u) / 100.0;
        lightness = adjust_channel(lightness, parameter(48u));
    } else {
        var hue_delta = parameter(0u);
        var saturation_delta = parameter(1u);
        var lightness_delta = parameter(2u);
        // Selection uses original source hue, and gray stays achromatic unless
        // Colorize is enabled.
        if (!is_achromatic) {
            for (var group = 0u; group < 6u; group += 1u) {
                let base = 3u + group * 7u;
                let weight = range_weight(original.x, base);
                hue_delta += parameter(base) * weight;
                saturation_delta += parameter(base + 1u) * weight;
                lightness_delta += parameter(base + 2u) * weight;
            }
        }
        hue = positive_mod(hue + hue_delta, TAU_DEGREES);
        if (!is_achromatic) {
            saturation = adjust_channel(saturation,
                clamp(saturation_delta, -100.0, 100.0));
        }
        lightness = adjust_channel(lightness,
            clamp(lightness_delta, -100.0, 100.0));
    }

    var adjusted = rgb_from_hsl(hue, saturation, clamp(lightness, 0.0, 1.0));
    if (hdr) {
        adjusted = adjusted * scale + vec3<f32>(offset);
    } else {
        adjusted = clamp(adjusted, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(output_image, coordinate, vec4<f32>(
        finite_f32(adjusted.r * alpha),
        finite_f32(adjusted.g * alpha),
        finite_f32(adjusted.b * alpha),
        alpha,
    ));
}
