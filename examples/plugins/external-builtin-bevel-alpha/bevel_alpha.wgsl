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

fn light_shade(rgb: vec3<f32>, alpha: f32, normal: vec3<f32>) -> vec4<f32> {
    let angle = radians(control(1u));
    let lamp = vec3<f32>(sin(angle), -cos(angle), 1.0) * 0.7071067812;
    let shade = (dot(normal, lamp) - lamp.z) * (2.0 * control(5u));
    let color = vec3<f32>(control(2u), control(3u), control(4u));
    let shaded = rgb * max(0.0, 1.0 + min(0.0, shade)) + alpha * max(0.0, shade) * color;
    return vec4<f32>(select(clamp(shaded, vec3<f32>(0.0), vec3<f32>(alpha)), shaded, params.hdr != 0u), alpha);
}

fn alpha_at(p: vec2<i32>) -> f32 {
    let hi = vec2<i32>(i32(params.width), i32(params.height)) - 1;
    return textureLoad(source, clamp(p, vec2<i32>(0), hi), 0).a;
}

fn alpha_gradient(pixel: vec2<i32>, spacing: i32) -> vec2<f32> {
    let x = vec2<i32>(spacing, 0);
    let y = vec2<i32>(0, spacing);
    return vec2<f32>(alpha_at(pixel + x) - alpha_at(pixel - x),
        alpha_at(pixel + y) - alpha_at(pixel - y)) / (2.0 * f32(spacing));
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let original = textureLoad(source, pixel, 0);
    let thickness = control(0u);
    if original.a <= 0.0 || thickness <= 0.0 || control(5u) <= 0.0 {
        textureStore(destination, pixel, original);
        return;
    }
    let near = max(1, i32(round(thickness * 0.35)));
    let far = max(near, i32(round(thickness * 0.8)));
    let slope = (alpha_gradient(pixel, near) * 0.75 + alpha_gradient(pixel, far) * 0.25) * thickness * 0.75;
    let normal = normalize(vec3<f32>(-slope, 1.0));
    textureStore(destination, pixel, light_shade(original.rgb, original.a, normal));
}
