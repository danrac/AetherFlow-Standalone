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

fn unit_hash(value: u32) -> f32 {
    var bits = value;
    bits = (bits ^ (bits >> 16u)) * 0x7feb352du;
    bits = (bits ^ (bits >> 15u)) * 0x846ca68bu;
    return f32((bits ^ (bits >> 16u)) >> 8u) / 16777216.0;
}

fn flash(rgb: vec3<f32>, color: vec3<f32>, mode: u32) -> vec3<f32> {
    switch mode {
        case 1u: { return rgb + color; }
        case 2u: { return max(vec3<f32>(0.0), rgb-color); }
        case 3u: { return rgb*color; }
        case 4u: { return abs(rgb-color); }
        case 5u: { return rgb+color-rgb*color; }
        case 6u: { return max(rgb,color); }
        case 7u: { return min(rgb,color); }
        default: { return color; }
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
    let period = control(5u);
    if period <= 0.0 {
        textureStore(destination, pixel, input);
        return;
    }
    let cycle = floor(params.time_seconds/period);
    let phase = params.time_seconds - cycle*period;
    let random = unit_hash(bitcast<u32>(cycle) ^ u32(control(9u)));
    if phase >= control(4u) && random >= control(6u)*0.01 {
        textureStore(destination, pixel, input);
        return;
    }
    let original_weight = control(3u)*0.01;
    if control(7u) > 0.5 {
        textureStore(destination, pixel, input*original_weight);
        return;
    }
    let strobe_color = vec3<f32>(control(0u), control(1u), control(2u));
    var output = mix(flash(rgb, strobe_color, u32(control(8u))), rgb, original_weight);
    if params.hdr == 0u {
        output = clamp(output, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
