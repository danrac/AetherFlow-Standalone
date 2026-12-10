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

fn operate(rgb: vec3<f32>, amount: vec3<f32>, mode: u32) -> vec3<f32> {
    let bytes = vec3<u32>(round(clamp(rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * 255.0));
    let mask = vec3<u32>(round(amount * 255.0));
    switch mode {
        case 0u: { return vec3<f32>(bytes & mask) / 255.0; }
        case 1u: { return vec3<f32>(bytes | mask) / 255.0; }
        case 2u: { return vec3<f32>(bytes ^ mask) / 255.0; }
        case 3u: { return rgb + amount; }
        case 4u: { return rgb - amount; }
        case 5u: { return abs(rgb - amount); }
        case 6u: { return min(rgb, amount); }
        case 7u: { return max(rgb, amount); }
        case 8u: { return select(rgb, vec3<f32>(0.0), rgb > amount); }
        case 9u: { return select(rgb, vec3<f32>(0.0), rgb < amount); }
        case 10u: { return select(vec3<f32>(0.0), vec3<f32>(1.0), rgb >= amount); }
        case 11u: { return rgb * amount; }
        default: { return rgb + amount - rgb * amount; }
    }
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
    let rgb = input.rgb / input.a;
    var output = max(operate(rgb, vec3<f32>(control(1u), control(2u), control(3u)) / 255.0, u32(control(0u))), vec3<f32>(0.0));
    if control(4u) > 0.5 {
        output = min(output, vec3<f32>(1.0));
    }
    if params.hdr == 0u {
        output = clamp(output, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
