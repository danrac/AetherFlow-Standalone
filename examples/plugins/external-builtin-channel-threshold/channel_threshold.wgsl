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


@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    let rgb = input.rgb / select(1.0, input.a, input.a > 0.0);
    var alpha = input.a;
    var out = rgb;

    let threshold = p(0u) / 255.0;
    let channel = u32(p(1u));
    let invert = p(2u) == 1.0;
    if channel == 3u {
        alpha = mix(select(0.0, 1.0, (input.a >= threshold) != invert), input.a, p(3u)*0.01);
        if input.a == 0.0 { alpha = 0.0; }
    } else {
        let hi = max(rgb.r, max(rgb.g, rgb.b));
        let lo = min(rgb.r, min(rgb.g, rgb.b));
        let sat = clamp((hi-lo) / max(1e-9, 1.0-abs(hi+lo-1.0)), 0.0, 1.0);
        let scalar = select(dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722)), sat, channel == 2u);
        let input_values = select(vec3<f32>(scalar), rgb, channel == 1u);
        let leveled = select(vec3<f32>(0.0), vec3<f32>(1.0),
            (input_values >= vec3<f32>(threshold)) != vec3<bool>(invert));
        out = mix(leveled, rgb, p(3u)*0.01);
    }
    if params.hdr == 0u {
        out = clamp(out, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(out * alpha, alpha));
}
