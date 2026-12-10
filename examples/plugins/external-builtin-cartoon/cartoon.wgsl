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

fn tap(p: vec2<i32>) -> vec4<f32> {
    let limit = vec2<i32>(i32(params.width), i32(params.height)) - 1;
    return textureLoad(source, clamp(p, vec2<i32>(0), limit), 0);
}

fn straight(value: vec4<f32>) -> vec3<f32> {
    return value.rgb / select(1.0, value.a, value.a > 0.0);
}

fn luma(rgb: vec3<f32>) -> f32 {
    return dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let original = textureLoad(source, pixel, 0);
    if original.a <= 0.0 {
        textureStore(destination, pixel, vec4<f32>(0.0));
        return;
    }
    let mode = u32(control(0u));
    let center = straight(original);
    let level = luma(center);
    var color = center;
    if mode != 1u {
        let radius = i32(round(control(1u)));
        let threshold = max(0.001, control(2u) * 0.01);
        if radius > 0 {
            // A sparse, symmetric bilateral footprint has fixed cost as
            // the radius grows. Color from transparent taps contributes zero.
            var sum = center;
            var weights = 1.0;
            let arms = array<vec2<i32>, 8>(
                vec2<i32>(1, 0), vec2<i32>(-1, 0), vec2<i32>(0, 1), vec2<i32>(0, -1),
                vec2<i32>(1, 1), vec2<i32>(1, -1), vec2<i32>(-1, 1), vec2<i32>(-1, -1));
            for (var i = 0u; i < 8u; i++) {
                let neighbor = tap(pixel + arms[i] * radius);
                let rgb = straight(neighbor);
                let delta = (luma(rgb) - level) / threshold;
                let weight = neighbor.a / (1.0 + delta * delta * 8.0);
                sum += weight * rgb;
                weights += weight;
            }
            color = sum / weights;
        }
        let intensity = luma(color);
        let steps = control(3u);
        let bands = intensity * steps;
        let quantized = floor(bands + 0.5) / steps;
        let shaded = mix(quantized, intensity, control(4u) * 0.01);
        if intensity > 1e-5 {
            color *= shaded / intensity;
        }
    }
    if mode != 0u {
        let width = control(6u);
        let offset = max(1, i32(round(width)));
        let gx = luma(straight(tap(pixel + vec2<i32>(offset, 0))))
            - luma(straight(tap(pixel - vec2<i32>(offset, 0))));
        let gy = luma(straight(tap(pixel + vec2<i32>(0, offset))))
            - luma(straight(tap(pixel - vec2<i32>(0, offset))));
        let high = control(5u) * 0.2;
        let low = high * (1.0 - control(7u) * 0.009);
        let edge = smoothstep(low, max(high, low + 1e-5), length(vec2<f32>(gx, gy)));
        let grey = (abs(1.0 - edge - control(9u) * 0.01) - 0.5) * control(10u) * 2.0 + 0.5;
        let ink = mix(1.0, clamp(grey, 0.0, 1.0), control(8u) * 0.01 * min(1.0, width));
        color = select(color * ink, vec3<f32>(ink), mode == 1u);
    }
    if params.hdr == 0u { color = clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)); }
    textureStore(destination, pixel, vec4<f32>(max(color, vec3<f32>(0.0)) * original.a, original.a));
}
