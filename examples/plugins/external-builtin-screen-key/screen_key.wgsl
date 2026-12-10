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

@group(0) @binding(3) var original: texture_2d<f32>;

fn dominant(c: vec3<f32>) -> u32 {
    if c.g > c.r && c.g >= c.b { return 1u; }
    if c.b > c.r && c.b > c.g { return 2u; }
    return 0u;
}

fn balance(rgb: vec3<f32>, channel: u32) -> f32 {
    let first = rgb[(channel + 1u) % 3u];
    let second = rgb[(channel + 2u) % 3u];
    return mix(min(first, second), max(first, second), control(5u) * 0.01);
}

fn load_color(p: vec2<i32>, size: vec2<i32>) -> vec4<f32> {
    return textureLoad(source, clamp(p, vec2<i32>(0), size - 1), 0);
}

fn raw_matte(src: vec4<f32>, key: vec3<f32>, channel: u32) -> f32 {
    if src.a <= 0.0 { return 0.0; }
    let rgb = src.rgb / src.a;
    let key_strength = max(key[channel] - balance(key, channel), 0.001);
    let key_amount = clamp((rgb[channel] - balance(rgb, channel)) * control(4u) * 0.01 / key_strength, 0.0, 1.0);
    let black = control(7u) * 0.01;
    let white = control(8u) * 0.01;
    return clamp((1.0 - key_amount - black) / max(white - black, 0.001), 0.0, 1.0);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let p = vec2<i32>(gid.xy);
    let size = vec2<i32>(i32(params.width), i32(params.height));
    let src = textureLoad(original, p, 0);
    let key = vec3<f32>(control(1u), control(2u), control(3u));
    let channel = dominant(key);
    let view = u32(control(0u));
    if view == 3u {
        textureStore(destination, p, src);
        return;
    }
    if params.stage_index == 0u {
        var filtered = src;
        let preblur = control(9u);
        if preblur > 0.1 {
            let step = max(1, i32(round(preblur * 0.5)));
            let x = vec2<i32>(step, 0);
            let y = vec2<i32>(0, step);
            let neighbors = load_color(p + x, size) + load_color(p - x, size)
                + load_color(p + y, size) + load_color(p - y, size);
            filtered = mix(src, (src * 4.0 + neighbors) * 0.125, min(1.0, preblur));
        }
        textureStore(destination, p, vec4<f32>(raw_matte(filtered, key, channel), 0.0, 0.0, 1.0));
        return;
    }

    var matte = load_color(p, size).r;
    if params.stage_index < 3u {
        let spread = control(10u);
        let soft = control(11u);
        let axis = select(vec2<i32>(0, 1), vec2<i32>(1, 0), params.stage_index == 1u);
        if abs(spread) > 0.01 {
            let delta = axis * max(1, i32(round(abs(spread))));
            let a = load_color(p - delta, size).r;
            let b = load_color(p + delta, size).r;
            let bound = select(min(matte, min(a, b)), max(matte, max(a, b)), spread > 0.0);
            matte = mix(matte, bound, min(1.0, abs(spread)));
        }
        if soft > 0.01 {
            let delta = axis * max(1, i32(round(soft * 0.5)));
            let a = load_color(p - delta, size).r;
            let b = load_color(p + delta, size).r;
            matte = mix(matte, 0.5 * matte + 0.25 * (a + b), min(1.0, soft));
        }
        textureStore(destination, p, vec4<f32>(matte, 0.0, 0.0, 1.0));
        return;
    }

    let alpha = clamp(matte * src.a, 0.0, 1.0);
    var output_pixel = vec4<f32>(0.0);
    if view == 1u {
        output_pixel = vec4<f32>(vec3<f32>(alpha), 1.0);
    } else if view == 2u {
        let status = select(select(0.5, 1.0, alpha >= 0.999), 0.0, alpha <= 0.001);
        output_pixel = vec4<f32>(vec3<f32>(status), 1.0);
    } else if alpha > 0.0 {
        var rgb = src.rgb / src.a;
        if control(12u) < 0.5 {
            rgb[channel] -= max(0.0, rgb[channel] - balance(rgb, channel)) * control(6u) * 0.01;
        }
        output_pixel = vec4<f32>(rgb * alpha, alpha);
    }
    textureStore(destination, p, output_pixel);
}
