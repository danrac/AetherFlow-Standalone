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

// Seven-segment display. Segment order is top, upper right, lower right,
// bottom, lower left, upper left, middle.
const MASKS: array<u32, 10> = array<u32, 10>(63u, 6u, 91u, 79u, 102u, 109u, 125u, 7u, 127u, 111u);
const SEGMENT_CENTERS: array<vec2<f32>,7> = array<vec2<f32>,7>(
    vec2<f32>(0.30, 0.10), vec2<f32>(0.52, 0.29), vec2<f32>(0.52, 0.71),
    vec2<f32>(0.30, 0.90), vec2<f32>(0.08, 0.71), vec2<f32>(0.08, 0.29), vec2<f32>(0.30, 0.50));

fn box_distance(p: vec2<f32>, half_size: vec2<f32>) -> f32 {
    let d = abs(p) - half_size;
    return length(max(d, vec2<f32>(0.0))) + min(max(d.x,d.y), 0.0);
}

fn digit_distance(p: vec2<f32>, digit: u32) -> f32 {
    var distance = 2.0;
    let mask = MASKS[digit];
    for (var i=0u; i<7u; i+=1u) {
        if (mask & (1u << i)) != 0u {
            let horizontal = i == 0u || i == 3u || i == 6u;
            let half_size = select(vec2<f32>(0.045, 0.135), vec2<f32>(0.145, 0.044), horizontal);
            distance = min(distance, box_distance(p - SEGMENT_CENTERS[i], half_size));
        }
    }
    return distance;
}

fn random_value(tick: i32, seed: u32) -> f32 {
    var h = bitcast<u32>(tick) ^ (0x9e3779b9u * seed + 0x41c6ce57u);
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    return f32((h ^ (h >> 16u)) >> 8u) / 16777216.0;
}

fn pow10(n: u32) -> u32 {
    var factor = 1u;
    for (var i = 0u; i < n; i += 1u) { factor *= 10u; }
    return factor;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let dims = vec2<f32>(f32(params.width), f32(params.height));
    let src = select(vec4<f32>(0.0), textureLoad(source,pixel,0), control(14u) > 0.5);
    let text_height = control(5u);
    // Reject everything outside a conservative text extent before formatting.
    let p = (vec2<f32>(pixel) + 0.5 - dims * vec2<f32>(control(3u),control(4u))) / text_height;
    let stride = 0.70 + control(10u) * 0.004;
    let aa = 0.5 / text_height;
    if abs(p.y) > 0.5+aa || abs(p.x) > 6.0*stride+aa {
        textureStore(destination,pixel,src);
        return;
    }

    let tick = i32(floor(clamp(params.time_seconds * control(13u), -1e8, 1e8)));
    let raw = control(0u) * select(1.0, random_value(tick,u32(control(12u))), control(11u) > 0.5);
    let decimals = u32(control(1u));
    let factor = pow10(decimals);
    let digits = u32(floor(abs(raw) * f32(factor) + 0.5));
    let whole = digits / factor;
    let negative = raw < 0.0 && digits != 0u;
    var whole_width = 1u;
    for (var copy = whole; copy > 9u; copy /= 10u) { whole_width += 1u; }
    whole_width = max(whole_width, u32(control(2u)));
    let decimal_point = u32(decimals > 0u);
    let entry_count = u32(negative) + whole_width + decimal_point + decimals;
    let local = p + vec2<f32>(f32(entry_count) * stride * 0.5, 0.5);
    let slot = i32(floor(local.x / stride));
    if slot < 0 || slot >= i32(entry_count) {
        textureStore(destination,pixel,src);
        return;
    }
    let t = vec2<f32>(local.x - f32(slot) * stride + (0.70-stride)*0.5, local.y);
    var distance = 2.0;
    if negative && slot == 0 {
        distance = box_distance(t - vec2<f32>(0.3,0.50), vec2<f32>(0.15,0.044));
    } else {
        let index = u32(slot) - u32(negative);
        if index < whole_width {
            let digit = (whole / pow10(whole_width-1u-index)) % 10u;
            distance = digit_distance(t,digit);
        } else if index == whole_width {
            distance = length(t-vec2<f32>(0.3,0.90))-0.055;
        } else {
            let digit = (digits / pow10(whole_width+decimals-index)) % 10u;
            distance = digit_distance(t,digit);
        }
    }

    let alpha = (1.0-smoothstep(-aa,aa,distance))*control(9u)*0.01;
    let tint = vec3<f32>(control(6u),control(7u),control(8u));
    textureStore(destination,pixel,vec4<f32>(tint*alpha,alpha)+src*(1.0-alpha));
}
