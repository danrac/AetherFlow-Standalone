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

const LEVELS = array<f32,5>(0.9, 0.95, 1.0, 1.05, 1.09);
const KNEES = array<f32,5>(0.0, 0.03, 0.05, 0.10, 0.20);
const LUMA = vec3<f32>(0.2126, 0.7152, 0.0722);

fn limit_luma(value: f32, end: f32, knee_width: f32) -> f32 {
    let start = end-knee_width;
    if value <= start || knee_width <= 0.0 { return clamp(value, 0.0, end); }
    return start + knee_width * (1.0 - exp((start-value)/knee_width));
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
    let limit = LEVELS[u32(control(0u))];
    let mode = u32(control(1u));
    let knee_width = limit * KNEES[u32(control(2u))];
    var output = rgb;
    if mode != 1u {
        let luma = dot(rgb,LUMA);
        output += vec3<f32>(limit_luma(luma,limit,knee_width)-luma);
    }
    if mode != 0u {
        let luma = dot(output,LUMA);
        let center = clamp(luma, 0.0, limit);
        let chroma = output-luma;
        let peak = max(chroma.r, max(chroma.g, chroma.b));
        let floor_value = min(chroma.r, min(chroma.g, chroma.b));
        let positive = (limit-center) / max(peak, 1e-6);
        let negative = center / max(-floor_value, 1e-6);
        let scale = min(1.0, min(select(1.0,positive,peak>1e-6),
            select(1.0,negative,floor_value < -1e-6)));
        output = center + chroma * scale;
    }
    output = clamp(output, vec3<f32>(0.0), vec3<f32>(limit));
    if control(3u) > 0.5 && any(abs(output-rgb) > vec3<f32>(0.0001)) {
        output = vec3<f32>(control(4u), control(5u), control(6u));
    }
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
