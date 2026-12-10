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

const luma_rgb: vec3<f32> = vec3<f32>(0.2126,0.7152,0.0722);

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
    let temperature = control(0u) / 300.0;
    let tint = control(1u) / 300.0;
    let balance = vec3<f32>(0.75 * temperature + 0.25 * tint, -0.5 * tint, -0.75 * temperature + 0.25 * tint);
    let corrected = rgb * exp2(balance + control(2u));
    let base = max(0.0, dot(corrected,luma_rgb));
    let moderate = clamp(base,0.0,1.0);
    let high = smoothstep(0.3,0.95,moderate);
    let low = 1.0 - smoothstep(0.025,0.55,moderate);
    // Stops keep highlights on a proportional scale even above SDR white.
    let tone = control(4u)*0.01*high + control(5u)*0.01*low
        + control(6u)*0.01*smoothstep(0.6,1.0,moderate)
        + control(7u)*0.01*(1.0-smoothstep(0.0,0.25,moderate));
    let pivot = 0.18;
    let slope = exp2(control(3u) * 0.01);
    let mapped = max(0.0, ((base-pivot)*slope+pivot)*exp2(tone));
    var output = corrected + vec3<f32>(mapped - base);
    let fade = clamp(control(9u)*0.002,0.0,0.3);
    output = mix(output,vec3<f32>(0.22),fade*(1.0-moderate));
    let chroma = clamp(max(max(output.r,output.g),output.b)-min(min(output.r,output.g),output.b),0.0,1.0);
    let boost = max(0.0,1.0+control(10u)*0.01*(1.0-chroma));
    let saturation = control(8u)*control(11u)*0.0001*boost;
    let grey = dot(output,luma_rgb);
    output = mix(vec3<f32>(grey),output,saturation);
    let bias = clamp(0.5+control(18u)*0.002,0.1,0.9);
    let split = smoothstep(bias*0.5,0.5+bias*0.5,moderate);
    let shadows = vec3<f32>(control(12u),control(13u),control(14u)) - 0.5;
    let highlights = vec3<f32>(control(15u),control(16u),control(17u)) - 0.5;
    output = max(vec3<f32>(0.0),output*exp2(2.0*mix(shadows,highlights,split)));
    if params.hdr == 0u {
        output = clamp(output, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    textureStore(destination, pixel, vec4<f32>(output * input.a, input.a));
}
