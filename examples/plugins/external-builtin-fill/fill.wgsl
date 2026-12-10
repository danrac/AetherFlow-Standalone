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
@group(0) @binding(3) var original: texture_2d<f32>;

fn control(index: u32) -> f32 {
    return params.values[index / 4u][index % 4u];
}

fn horizontal_radius() -> i32 {
    return i32(floor(clamp(control(4u), 0.0, 128.0) + 0.5));
}

fn vertical_input(pixel: vec2<i32>) -> f32 {
    if horizontal_radius() == 0 {
        return textureLoad(original, pixel, 0).a;
    }
    return textureLoad(source, pixel, 0).r;
}

fn alpha_at(x: i32, y: i32) -> f32 {
    if x < 0 || y < 0 || x >= i32(params.width) || y >= i32(params.height) { return 0.0; }
    return textureLoad(source, vec2<i32>(x, y), 0).a;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let horizontal = params.stage_index == 0u;
    let raw_radius = select(control(5u), control(4u), horizontal);
    // EffectCraft stores feather in pixels. A centered box feather is the
    // bounded separable approximation used here; each pass has at most 257 taps.
    let radius = i32(floor(clamp(raw_radius, 0.0, 128.0) + 0.5));
    var coverage = 0.0;
    if horizontal {
        if radius == 0 {
            coverage = textureLoad(source, pixel, 0).a;
        } else {
            for (var offset = -radius; offset <= radius; offset = offset + 1) {
                coverage += alpha_at(pixel.x + offset, pixel.y);
            }
            coverage /= f32(2 * radius + 1);
        }
        textureStore(destination, pixel, vec4<f32>(coverage, 0.0, 0.0, 1.0));
        return;
    }

    // The horizontal pass stores its matte in red; finish with vertical blur.
    if radius == 0 {
        coverage = vertical_input(pixel);
    } else {
        for (var offset = -radius; offset <= radius; offset = offset + 1) {
            let y = pixel.y + offset;
            if y >= 0 && y < i32(params.height) {
                coverage += vertical_input(vec2<i32>(pixel.x, y));
            }
        }
        coverage /= f32(2 * radius + 1);
    }
    let mask = select(coverage, 1.0 - coverage, control(3u) > 0.5);
    let alpha = clamp(mask, 0.0, 1.0) * clamp(control(6u), 0.0, 1.0);
    let color = clamp(vec3<f32>(control(0u), control(1u), control(2u)), vec3<f32>(0.0), vec3<f32>(1.0));
    textureStore(destination, pixel, vec4<f32>(color * alpha, alpha));
}
