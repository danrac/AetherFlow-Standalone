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
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var destination: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;

fn p(index: u32) -> f32 {
    return params.values[index / 4u][index % 4u];
}


fn adjust(value: f32, brightness: f32, contrast: f32, legacy: bool) -> f32 {
    if brightness == 0.0 && contrast == 0.0 { return value; }
    if legacy {
        let slope = select(1.0 + contrast, 1.0 / (1.0 - 0.99 * contrast), contrast >= 0.0);
        return max(0.0, (value + brightness - 0.5) * slope + 0.5);
    }
    if value >= 1.0 { return value; }
    let exponent = exp2(1.24 * brightness);
    let bright = 1.0 - pow(1.0 - max(0.0, value), exponent);
    let strength = 1.0 + 0.53 * abs(contrast);
    let shape = select(1.0 / strength, strength, contrast >= 0.0);
    return select(1.0 - 0.5 * pow(2.0 * (1.0 - bright), shape),
        0.5 * pow(2.0 * bright, shape), bright < 0.5);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0, input.a, input.a > 0.0);
    let alpha = input.a;
    var out = rgb;

    let brightness = p(0u) * 0.01;
    let contrast = p(1u) * 0.01;
    let legacy = p(2u) == 1.0;
    out = vec3<f32>(adjust(rgb.r, brightness, contrast, legacy),
        adjust(rgb.g, brightness, contrast, legacy), adjust(rgb.b, brightness, contrast, legacy));
    if params.hdr == 0u {
        out = clamp(out, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(out * alpha, alpha));
}
