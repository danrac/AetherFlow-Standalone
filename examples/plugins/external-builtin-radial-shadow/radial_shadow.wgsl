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

fn local_basis() -> mat2x2<f32> {
    return mat2x2<f32>(vec2<f32>(control(32u), control(33u)),
        vec2<f32>(control(34u), control(35u)));
}

fn layer_size() -> vec2<f32> {
    return vec2<f32>(control(38u), control(39u));
}

fn tap_clear(pos: vec2<i32>) -> vec4<f32> {
    let size = vec2<i32>(i32(params.width), i32(params.height));
    if any(pos < vec2<i32>(0)) || any(pos >= size) { return vec4<f32>(0.0); }
    return textureLoad(source, pos, 0);
}

fn sample_clear(at: vec2<f32>) -> vec4<f32> {
    let pos = vec2<i32>(floor(at));
    let f = fract(at);
    let a = mix(tap_clear(pos), tap_clear(pos + vec2<i32>(1, 0)), f.x);
    let b = mix(tap_clear(pos + vec2<i32>(0, 1)), tap_clear(pos + vec2<i32>(1, 1)), f.x);
    return mix(a, b, f.y);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let original = textureLoad(source, pixel, 0);
    let multiplier = 1.0 + 0.01 * control(6u);
    let basis = local_basis();
    let determinant = basis[0].x * basis[1].y - basis[1].x * basis[0].y;
    let shadow_only = control(10u) > 0.5;
    var result = select(original, vec4<f32>(0.0), shadow_only);
    if abs(determinant) >= 1e-8 && control(3u) > 0.0 {
        let authored_light = vec2<f32>(control(4u), control(5u)) * layer_size()
            - vec2<f32>(control(36u), control(37u)) - 0.5;
        let light = vec2<f32>(
            basis[1].y * authored_light.x - basis[1].x * authored_light.y,
            basis[0].x * authored_light.y - basis[0].y * authored_light.x) / determinant;
        let at = light + (vec2<f32>(pixel) - light) / multiplier;
        let soft = control(7u) * 0.5 / multiplier;
        var projected = sample_clear(at);
        if soft >= 0.25 {
            let x = vec2<f32>(soft, 0.0);
            let y = vec2<f32>(0.0, soft);
            projected = (projected * 4.0 + sample_clear(at - x) + sample_clear(at + x)
                + sample_clear(at - y) + sample_clear(at + y)) * 0.125;
        }
        let color = vec3<f32>(control(0u), control(1u), control(2u));
        let influence = control(9u) * 0.01;
        let projected_rgb = projected.rgb / max(projected.a, 1e-8);
        var alpha = projected.a * control(3u) * 0.01;
        if control(8u) > 0.5 { alpha *= 1.0 - original.a; }
        let shadow = vec4<f32>(mix(color, projected_rgb, influence) * alpha, alpha);
        result += shadow * (1.0 - result.a);
    }
    textureStore(destination, pixel, result);
}
