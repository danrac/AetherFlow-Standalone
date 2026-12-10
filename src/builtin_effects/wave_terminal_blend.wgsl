// Private candidate derived from the exact shipped Wave shader
// examples/plugins/external-builtin-wave/wave.wgsl (SHA-256
// 2e191aa3203d2d1fd23b7ff6dab54c7871c6bdc5b27c3cb06f1cb72a34ffecdc).
// The package file remains untouched. Admission must compare the loaded
// manifest and shader against the pinned shipped artifacts before this shader
// can be selected.
struct Params {
    width: u32,
    height: u32,
    hdr: u32,
    parameter_count: u32,
    time_seconds: f32,
    stage_index: u32,
    blend_mode: u32,
    pad1: u32,
    values: array<vec4<f32>, 64>,
};

@group(0) @binding(0) var source_tex: texture_2d<f32>;
@group(0) @binding(1) var output_tex: texture_storage_2d<rgba32float, write>;
@group(0) @binding(2) var<uniform> params: Params;
@group(0) @binding(4) var backdrop_tex: texture_2d<f32>;

var<workgroup> wave_result: array<vec4<f32>, 64>;

fn p(i: u32) -> f32 { return params.values[i / 4u][i % 4u]; }

fn load_at(x: i32, y: i32) -> vec4<f32> {
    if x < 0 || y < 0 || x >= i32(params.width) || y >= i32(params.height) {
        return vec4<f32>(0.0);
    }
    return textureLoad(source_tex, vec2<i32>(x, y), 0);
}

fn sample_at(x: f32, y: f32) -> vec4<f32> {
    let ix = i32(floor(x));
    let iy = i32(floor(y));
    let fx = x - f32(ix);
    let fy = y - f32(iy);
    let w00 = (1.0 - fx) * (1.0 - fy);
    let w10 = fx * (1.0 - fy);
    let w01 = (1.0 - fx) * fy;
    let w11 = fx * fy;
    return load_at(ix, iy) * w00 + load_at(ix + 1, iy) * w10
        + load_at(ix, iy + 1) * w01 + load_at(ix + 1, iy + 1) * w11;
}

fn composite_pixel(dst: vec4<f32>, src: vec4<f32>) -> vec4<f32> {
    let a = src.a;
    let b = dst.a;
    if params.blend_mode == 0u { return src + dst * (1.0 - a); }
    var result = vec4<f32>(0.0, 0.0, 0.0, a + b * (1.0 - a));
    for (var i = 0u; i < 3u; i = i + 1u) {
        let s = select(0.0, src[i] / a, a > 0.0);
        let d = select(0.0, dst[i] / b, b > 0.0);
        var mixed = s;
        switch params.blend_mode {
            case 1u: { mixed = s * d; }
            case 4u: { mixed = min(s + d, 1.0); }
            default: {}
        }
        result[i] = src[i] * (1.0 - b) + dst[i] * (1.0 - a) + a * b * mixed;
    }
    return result;
}

@compute @workgroup_size(8, 8, 1)
fn main(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_index) lane: u32,
) {
    let in_bounds = gid.x < params.width && gid.y < params.height;
    var value = vec4<f32>(0.0);
    if in_bounds {
        // Preserve the shipped Wave scalar/operation order exactly through
        // the RGBA32F producer boundary before compositing.
        let amount = clamp(p(0u), 0.0, 200.0);
        let scale = max(p(1u), 2.0);
        let speed = p(2u);
        let phase = params.time_seconds * speed;
        let dy = f32(gid.y);
        let dx = sin((dy / scale) * 6.283185307179586 + phase) * amount;
        value = sample_at(f32(gid.x) + dx, dy);
    }
    wave_result[lane] = value;
    workgroupBarrier();
    if !in_bounds { return; }
    let pixel = vec2<i32>(gid.xy);
    let rounded_wave = wave_result[lane];
    let backdrop = textureLoad(backdrop_tex, pixel, 0);
    textureStore(output_tex, pixel, composite_pixel(backdrop, rounded_wave));
}
