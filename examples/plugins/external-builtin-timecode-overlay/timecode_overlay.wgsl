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

fn make_digit(value: u32, second_digit: bool) -> u32 {
    return select(value / 10u, value % 10u, second_digit);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let dims = vec2<f32>(f32(params.width), f32(params.height));
    let src = select(vec4<f32>(0.0), textureLoad(source, pixel, 0), control(15u) > 0.5);
    let text_height = max(1.0, control(5u));
    let p = (vec2<f32>(pixel) + 0.5 - dims*vec2<f32>(control(3u),control(4u))) / text_height;
    let format = u32(control(0u));
    let fps = u32(control(1u));
    let position = control(2u);
    let raw_frame = floor(clamp(params.time_seconds * f32(fps) + 1e-5, -1e8, 1e8)) + position;
    let frame = u32(abs(raw_frame));
    let negative = raw_frame < 0.0;
    let digits_for_frame = 9u;
    let count = select(11u, digits_for_frame, format == 1u) + u32(negative);
    let stride = 0.70;
    let width = f32(count) * stride;
    let opacity = control(9u)*0.01;
    let aa = 0.5 / text_height;
    let local = p + vec2<f32>(width * 0.5, 0.5);
    let padding = 0.115;
    if any(local < vec2<f32>(-padding-aa)) || any(local > vec2<f32>(width+padding+aa,1.0+padding+aa)) {
        textureStore(destination,pixel,src);
        return;
    }
    var bg = src;
    if control(10u) > 0.5 {
        let box = box_distance(p, vec2<f32>(width * 0.5 + padding,0.5+padding));
        let alpha = (1.0 - smoothstep(-aa,aa,box)) * opacity * control(14u)*0.01;
        bg = vec4<f32>(vec3<f32>(control(11u),control(12u),control(13u))*alpha,alpha) + bg*(1.0-alpha);
    }
    let slot = i32(floor(local.x / stride));
    var distance = 2.0;
    if slot >= 0 && slot < i32(count) {
        let t = vec2<f32>(local.x - f32(slot) * stride, local.y);
        if negative && slot == 0 {
            distance = box_distance(t - vec2<f32>(0.3,0.50), vec2<f32>(0.15,0.045));
        } else if format == 1u {
            let k = (count - 1u) - u32(slot);
            var power = 1u;
            for (var i = 0u; i < k; i += 1u) { power *= 10u; }
            if frame >= power || k == 0u { distance = digit_distance(t, (frame / power) % 10u); }
        } else {
            let index = u32(slot) - u32(negative);
            let seconds = frame / fps;
            var value = (seconds / 3600u) % 100u;
            switch index {
                case 0u,1u: { distance = digit_distance(t, make_digit(value,index == 1u)); }
                case 3u,4u: {
                    value = (seconds / 60u) % 60u;
                    distance = digit_distance(t, make_digit(value,index == 4u));
                }
                case 6u,7u: {
                    value = seconds % 60u;
                    distance = digit_distance(t, make_digit(value,index == 7u));
                }
                case 9u,10u: {
                    value = frame % fps;
                    distance = digit_distance(t, make_digit(value,index == 10u));
                }
                default: {
                    distance = min(length(t-vec2<f32>(0.3,0.35)),length(t-vec2<f32>(0.3,0.65)))-0.055;
                }
            }
        }
    }
    let alpha = (1.0 - smoothstep(-aa,aa,distance))*opacity;
    let color = vec3<f32>(control(6u),control(7u),control(8u));
    textureStore(destination,pixel,vec4<f32>(color*alpha,alpha)+bg*(1.0-alpha));
}
