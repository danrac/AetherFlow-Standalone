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

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if gid.x >= params.width || gid.y >= params.height { return; }
    let pixel = vec2<i32>(gid.xy);
    let input = textureLoad(source, pixel, 0);
    if input.a <= 0.0 {
        textureStore(destination, pixel, vec4<f32>(0.0));
        return;
    }

    let white = control(0u) > 0.5;
    let matte = select(vec3<f32>(0.0), vec3<f32>(1.0), white);
    let rgb = input.rgb / input.a;
    let distance = abs(rgb - matte);
    let strength = max(distance.r, max(distance.g, distance.b));
    let level = select(control(1u), 1.0 - control(2u), white);
    let coverage = clamp((strength - level) / max(1.0 - level, 0.00001), 0.0, 1.0);
    let softness = control(3u);
    let falloff = select(1.0, smoothstep(0.0, max(softness, 0.00001), coverage), softness > 0.0);
    let key = coverage * falloff;
    let restored = select(rgb, (rgb - matte * (1.0 - key)) / max(key, 0.00001), control(4u) > 0.5);
    let result = select(restored, clamp(restored, vec3<f32>(0.0), vec3<f32>(1.0)), control(5u) > 0.5);
    let alpha = input.a * key;
    textureStore(destination, pixel, vec4<f32>(result * alpha, alpha));
}
